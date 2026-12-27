//! The editor's Captions tab: what was said, line by line, to be put right by typing over it. The
//! words that are put right are learned, so they are known the next time (see `clips::voice`).

use super::*;
use crate::clips::captions::{Line as Row, Style};
use crate::clips::hear::{self, Job as Listening, Lesson, Model, Spoken};
use crate::clips::{voice, whisper};

/// A recording longer than this isn't listened to until it is asked for.
const BY_ITSELF: i64 = 600 * SECOND;

/// What the editor knows about the captions beside the edit itself.
#[derive(Default)]
pub(super) struct Captions {
    /// The clip being listened to.
    job: Option<(PathBuf, Listening)>,
    lessons: Vec<(Lesson, String)>,
    /// A clip that couldn't be listened to, and why.
    failed: Option<(PathBuf, String)>,
    /// Long ones that were asked for.
    wanted: Vec<PathBuf>,
    /// The line being typed in: its clip, when it begins and what is typed so far.
    typing: Option<(usize, i64, String)>,
}

/// The box a line is typed over in.
fn field(clip: usize, from: i64) -> egui::Id {
    egui::Id::new(("caption", clip, from))
}

/// A line with a bar under it that fills up.
fn progress(ui: &mut egui::Ui, text: &str, part: f32) {
    let p = pal();
    ui.label(rt(text).size(12.5).color(p.muted));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
    ui.painter().rect_filled(r, Rounding::same(2.5), p.inset);
    let done = Rect::from_min_size(r.min, vec2(r.width() * part.clamp(0.0, 1.0), r.height()));
    ui.painter().rect_filled(done, Rounding::same(2.5), p.accent);
}

/// Which model writes the captions: how good and how fast, and how big it is.
pub(in crate::ui) fn model_picks(ui: &mut egui::Ui, model: &mut Model) {
    let mut both = [(Model::Quick, "Fast"), (Model::Careful, "Accurate")];
    if ui.layout().prefer_right_to_left() {
        both.reverse();
    }
    segmented(ui, model, &both);
}

/// Has a model brought in, or shows how far it is. Nothing where it is here already.
pub(in crate::ui) fn model_box(ui: &mut egui::Ui, model: &mut Model) {
    if let Some((_, part)) = hear::coming() {
        progress(ui, &tf!("Downloading the speech model… {}", format!("{:.0}%", part * 100.0)), part);
        if art::button(ui, Icon::Cross, "Stop", "", Coat::Edged, true).clicked() {
            hear::stop_bringing();
        }
        return;
    }
    if model.here() {
        return;
    }
    if !whisper::able() {
        ui.add(egui::Label::new(rt(whisper::TOO_OLD).size(12.5).color(pal().muted)).wrap());
        return;
    }
    let size = megabytes(model.bytes());
    if art::button(ui, Icon::From, &tf!("Download ({})", size), "It comes from Hugging Face, where whisper.cpp publishes it", Coat::Main, true).clicked() {
        let ctx = ui.ctx().clone();
        hear::bring(*model, move || ctx.request_repaint());
    }
    if let Some(why) = hear::trouble() {
        ui.add(egui::Label::new(rt(&why).size(12.5).color(pal().danger)).wrap());
    }
}

impl Editor {
    /// Whether this clip has a microphone to listen to.
    fn has_mic(&self, clip: usize) -> bool {
        self.voices(clip).contains(&Voice::Mic)
    }

    /// The captions' settings as chosen here, for the next clip to begin with.
    pub(in crate::ui) fn captions_chosen(&self) -> Option<Style> {
        self.hist.now.captions.filter(|_| self.hold.is_none())
    }

    pub(super) fn captions_mut(&mut self) -> &mut Style {
        let now = self.hist.now.captions();
        self.hist.now.captions.get_or_insert(now)
    }

    /// Whether captions are being written just now.
    pub(super) fn listening(&self) -> bool {
        self.captions.job.is_some()
    }

    /// Changes what was said in a clip, wherever it is in the edit, without it being a step to undo.
    fn heard_in(&mut self, path: &Path, change: impl Fn(&mut Option<Spoken>)) {
        self.hist.quietly(|e| e.clips.iter_mut().filter(|c| c.path == path).for_each(|c| change(&mut c.said)));
    }

    /// Takes in the lines that have been written, and has the next clip listened to.
    pub(super) fn listen(&mut self, ctx: &egui::Context) -> Option<Ask> {
        let mut say = None;
        if let Some((path, job)) = self.captions.job.take() {
            // Asked before the lines are taken, or the last ones could be missed.
            let done = job.done();
            let new = job.take();
            if !new.is_empty() {
                self.heard_in(&path, |s| s.get_or_insert_with(Spoken::default).lines.extend(new.iter().cloned()));
            }
            let there = self.hist.now.clips.iter().any(|c| c.path == path);
            match (done, job.trouble()) {
                (true, Some(why)) => self.captions.failed = Some((path, why)),
                (true, None) => self.heard_in(&path, |s| s.get_or_insert_with(Spoken::default).done = true),
                (false, _) if there && self.hist.now.captions().on => self.captions.job = Some((path, job)),
                (false, _) => {}
            }
        }
        let mut lessons = std::mem::take(&mut self.captions.lessons);
        lessons.retain(|(lesson, word)| {
            let Some((learned, turned)) = lesson.take() else { return true };
            for (was, is) in &turned {
                self.heard_in(&lesson.path, |s| {
                    if let Some(l) = s.iter_mut().flat_map(|s| s.lines.iter_mut()).find(|l| *l == was) {
                        *l = is.clone();
                    }
                });
            }
            if learned > 0 {
                say = Some(Ask::Say(Note::good(if turned.is_empty() { tf!("Padloom will know “{}” by how you say it", word) } else { tf!("Padloom knows “{}” by how you say it now. Lines put right with it: {}", word, turned.len()) })));
            }
            false
        });
        self.captions.lessons.extend(lessons);
        if self.captions.job.is_none() && self.hist.now.captions().on && !self.posed {
            self.next_clip(ctx);
        }
        say
    }

    fn next_clip(&mut self, ctx: &egui::Context) {
        let Some(model) = self.model.ready() else { return };
        let next = (0..self.hist.now.clips.len()).find(|n| {
            let c = &self.hist.now.clips[*n];
            let wanted = c.length <= BY_ITSELF || self.captions.wanted.contains(&c.path);
            wanted && self.has_mic(*n) && !c.said.as_ref().is_some_and(|s| s.done) && self.captions.failed.as_ref().is_none_or(|f| f.0 != c.path)
        });
        let Some(path) = next.map(|n| self.hist.now.clips[n].path.clone()) else { return };
        // One that was left halfway is begun again.
        self.heard_in(&path, |s| *s = None);
        let game = notes::about(&path).game.or_else(|| Some(title_of(&stem(&path))));
        let c = ctx.clone();
        self.captions.job = Some((path.clone(), Listening::start(&path, game, model, move || c.request_repaint())));
    }

    pub(super) fn captions_tab(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        let clip = self.head().clip;
        if !(0..self.hist.now.clips.len()).any(|c| self.has_mic(c)) {
            hint(ui, "Captions are written from your microphone, and it wasn't recorded with this clip.");
            hint(ui, "Switch on “Record my microphone” in the clip settings, and clips recorded from then on can have captions.");
            return;
        }
        let was = self.hist.now.captions();
        let mut style = was;
        switch_row(ui, "Show captions", &mut style.on);
        if style.on != was.on {
            self.hist.now.captions = Some(style);
        }
        if !style.on {
            hint(ui, "What you say in the microphone, written over the picture as you say it.");
            return;
        }
        let path = self.hist.now.clips[clip].path.clone();
        let said = self.hist.now.clips[clip].said.clone().unwrap_or_default();
        if self.model.ready().is_none() {
            hint(ui, "Captions are written on this PC, by a speech model that is downloaded once. What you say is never sent anywhere.");
            model_picks(ui, &mut self.model);
            model_box(ui, &mut self.model);
        } else if let Some((_, job)) = self.captions.job.as_ref().filter(|j| j.0 == path) {
            progress(ui, &tf!("Writing the captions… {}", format!("{:.0}%", job.part() * 100.0)), job.part());
            // How far it is changes without the picture doing so.
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        } else if let Some((_, why)) = self.captions.failed.as_ref().filter(|f| f.0 == path) {
            ui.add(egui::Label::new(rt(&tf!("The captions could not be written: {}", why)).size(12.5).color(p.danger)).wrap());
            if art::button(ui, Icon::Redo, "Try again", "", Coat::Edged, true).clicked() {
                self.captions.failed = None;
            }
        } else if !self.has_mic(clip) {
            hint(ui, "The microphone wasn't recorded with the clip at the playhead.");
        } else if !said.done && self.hist.now.clips[clip].length > BY_ITSELF && !self.captions.wanted.contains(&path) {
            hint(ui, "This is a long recording, so its captions are only written when you ask for them.");
            if art::button(ui, Icon::Words, "Write captions", "", Coat::Edged, true).clicked() {
                self.captions.wanted.push(path.clone());
            }
        } else if said.done && said.lines.is_empty() {
            hint(ui, "Nobody is heard in the microphone in this clip.");
        }
        if self.hist.now.clips[clip].mute.mic && !said.lines.is_empty() {
            hint(ui, "The microphone is muted on this clip, so its captions are hidden.");
        }
        if !said.lines.is_empty() {
            self.rows(ui, clip, &path, &said.lines);
            hint(ui, "Type over anything that is wrong. Padloom learns how you say the words you put right.");
        }
        ui.add_space(4.0);
        let mut style = self.hist.now.captions();
        let was = style;
        let shown = format!("{:.0}", style.size * 100.0);
        slide_row(ui, "Text size", &mut style.size, 0.03..=0.2, Style::default().size, shown);
        head_line(ui, "Style");
        dress_picks(ui, &mut style.dress);
        head_line(ui, "Colour");
        colour_picks(ui, &mut style.colour);
        ui.add_space(4.0);
        switch_row(ui, "Light up each word as it is said", &mut style.follow);
        if art::button(ui, Icon::Centre, "Back to the middle", "", Coat::Edged, (style.x, style.y) != (Style::default().x, Style::default().y)).clicked() {
            (style.x, style.y) = (Style::default().x, Style::default().y);
        }
        if style != was {
            self.hist.now.captions = Some(style);
        }
        let known = voice::known(|l| l.names().into_iter().map(str::to_string).collect::<Vec<_>>());
        if !known.is_empty() {
            ui.add_space(4.0);
            head_line(ui, "Words it knows from you");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for word in known.iter().take(80) {
                    if art::button(ui, Icon::Cross, word, "Forget this word", Coat::Edged, true).clicked() {
                        voice::known(|l| l.forget(word));
                    }
                }
            });
        }
        if said.done && self.captions.job.is_none() && self.model.ready().is_some() {
            ui.add_space(4.0);
            if art::button(ui, Icon::Redo, "Write them again", "Listens to the clip once more. What you changed in its captions goes; the words Padloom learned stay", Coat::Edged, true).clicked() {
                self.captions.wanted.push(path.clone());
                self.heard_in(&path, |s| *s = None);
            }
        }
    }

    /// The lines of a clip, each to be typed over.
    fn rows(&mut self, ui: &mut egui::Ui, clip: usize, path: &Path, lines: &[Row]) {
        let p = pal();
        let head = self.head();
        let on = crate::clips::captions::showing(lines, head.at).map(|n| n.0);
        let parts = self.hist.now.clips[clip].parts.clone();
        ui.spacing_mut().item_spacing.y = 4.0;
        let mut done: Option<(usize, String)> = None;
        for (n, line) in lines.iter().enumerate() {
            // What is said in a part that was taken out isn't in the video.
            if !parts.iter().any(|q| q.keep && line.from() < q.to && q.from < line.to()) {
                continue;
            }
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
            let typing = self.captions.typing.as_ref().is_some_and(|t| (t.0, t.1) == (clip, line.from()));
            if !ui.is_rect_visible(r) && !typing {
                continue;
            }
            let id = field(clip, line.from());
            let now = on == Some(n);
            let over = ui.rect_contains_pointer(r);
            let edge = if typing || now { p.accent } else { p.border };
            ui.painter().rect(r, Rounding::same(7.0), if now { p.accent_dim } else { p.inset }, Stroke::new(1.0_f32, edge));
            let time = Rect::from_min_size(r.min, vec2(46.0, r.height()));
            let heard = ui.interact(time, id.with("time"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(ts("Play it from here"));
            ui.painter().text(time.center() + vec2(2.0, 0.0), Align2::CENTER_CENTER, join::clock(line.from()), FontId::new(12.0, figures()), if heard.hovered() { p.text } else { p.muted });
            if heard.clicked() {
                self.go(Spot { clip, at: line.from() });
                self.player.play();
            }
            let bin = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(24.0, 24.0));
            if over || typing {
                let gone = ui.interact(bin, id.with("bin"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(ts("Remove this line"));
                Icon::Cross.paint(ui.painter(), bin.center(), 11.0, if gone.hovered() { p.text } else { p.muted });
                if gone.clicked() {
                    self.captions.typing = None;
                    done = Some((n, String::new()));
                    continue;
                }
            }
            let mut text = self.captions.typing.as_ref().filter(|_| typing).map_or_else(|| line.text(), |t| t.2.clone());
            let space = Rect::from_min_max(pos2(time.right(), r.top()), pos2(bin.left(), r.bottom()));
            let resp = ui.put(space, egui::TextEdit::singleline(&mut text).id(id).frame(false).margin(egui::Margin::symmetric(4.0, 7.0)).desired_width(space.width() - 8.0).font(FontId::proportional(13.0)));
            if resp.gained_focus() {
                self.player.pause();
                if !now {
                    self.go(Spot { clip, at: line.from() });
                }
            }
            if resp.lost_focus() {
                self.captions.typing = None;
                // Escape leaves it as it was.
                if text != line.text() && !ui.input(|i| i.key_pressed(Key::Escape)) {
                    done = Some((n, text));
                }
            } else if resp.has_focus() {
                self.captions.typing = Some((clip, line.from(), text));
            }
        }
        if let Some((n, text)) = done {
            self.put_right(ui.ctx(), clip, path, n, &text);
        }
    }

    /// Has a line say something else, and learns from it. A line with nothing left in it goes.
    fn put_right(&mut self, ctx: &egui::Context, clip: usize, path: &Path, n: usize, text: &str) {
        let Some(lines) = self.hist.now.clips[clip].said.as_mut().map(|s| &mut s.lines).filter(|l| n < l.len()) else { return };
        if text.trim().is_empty() {
            lines.remove(n);
            return;
        }
        let fixes = lines[n].change(text);
        if fixes.is_empty() {
            return;
        }
        let (word, lines) = (fixes.iter().map(|f| f.text.trim_matches(|c: char| !c.is_alphanumeric())).collect::<Vec<_>>().join(", "), lines.clone());
        let c = ctx.clone();
        self.captions.lessons.push((Lesson::start(path, fixes, lines, move || c.request_repaint()), word));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Desk;
    use super::*;
    use crate::clips::captions::{Said, lines};
    use crate::clips::hear::tests::{Made, sentence};
    use crate::clips::save::tests::{reel, scratch};
    use egui::{Event, Modifiers};

    /// Lines as if they had been heard, a word every quarter of a second.
    fn heard(text: &str) -> Spoken {
        let each = SECOND / 4;
        Spoken { lines: lines(text.split(' ').enumerate().map(|(n, w)| Said { text: w.into(), from: n as i64 * each, to: n as i64 * each + each * 9 / 10, ..Default::default() }).collect()), done: true }
    }

    fn texts(d: &Desk) -> Vec<String> {
        d.e.hist.now.clips[0].said.iter().flat_map(|s| s.lines.iter().map(|l| l.text())).collect()
    }

    /// Clicks a line, and puts something else in it.
    fn retype(d: &mut Desk, from: i64, text: &str) {
        d.frame(vec![]);
        let at = d.ctx.read_response(field(0, from)).expect("the line shows").rect.center();
        d.click(at);
        assert!(d.e.captions.typing.is_some(), "a click puts the cursor in it");
        d.key(Key::A, Modifiers::COMMAND);
        d.frame(vec![Event::Text(text.into())]);
    }

    #[test]
    fn a_line_is_typed_over() {
        let path = scratch("typed over.mp4");
        reel(&path, 240, 60, 2);
        let mut d = Desk::new(&path);
        d.e.hist.quietly(|e| {
            e.captions = Some(Style::default());
            e.clips[0].said = Some(heard("the cap can is planting. watch the stairs now"));
        });
        d.e.tab = Tab::Captions;
        let was = texts(&d);
        assert!(was.len() > 1, "{was:?}");
        retype(&mut d, 0, "the Kapkan is planting.");
        // Nothing typed is a command of the editor, nor in the video before it is finished.
        assert_eq!(d.e.hist.now.clips[0].parts.len(), 1);
        assert_eq!(texts(&d), was);
        d.key(Key::Enter, Modifiers::NONE);
        d.frame(vec![]);
        assert_eq!((texts(&d)[0].as_str(), &texts(&d)[1..]), ("the Kapkan is planting.", &was[1..]));
        assert_eq!(d.e.captions.lessons.len(), 1, "it is learned from");
        d.wait(|e| e.captions.lessons.is_empty());
        // Escape leaves the line, and the editor, as they were.
        retype(&mut d, 0, "something else");
        assert!(d.key(Key::Escape, Modifiers::NONE).is_none());
        d.frame(vec![]);
        assert_eq!(texts(&d)[0], "the Kapkan is planting.");
        // One step back is the line as it was heard; emptied, it is gone.
        d.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(texts(&d), was);
        retype(&mut d, 0, " ");
        d.key(Key::Enter, Modifiers::NONE);
        d.frame(vec![]);
        assert_eq!(texts(&d), was[1..]);
    }

    #[test]
    fn captions_are_dragged_and_sized_on_the_picture() {
        let path = scratch("captions by hand.mp4");
        reel(&path, 240, 60, 2);
        let mut d = Desk::new(&path);
        d.e.hist.quietly(|e| {
            e.captions = Some(Style::default());
            e.clips[0].said = Some(heard("watch the stairs"));
        });
        d.click(d.on_line(0.3, 45.0));
        d.wait(|e| e.want.is_none());
        let pic = d.picture();
        let on = |x: f32, y: f32| pic.min + vec2(x, y) * pic.size();
        let was = d.e.hist.now.captions();
        d.drag(on(was.x, was.y), on(0.3, 0.2));
        let s = d.e.hist.now.captions();
        assert!((s.x - 0.3).abs() < 0.02 && (s.y - 0.2).abs() < 0.02 && d.e.tab == Tab::Captions, "{s:?}");
        assert_eq!(d.e.captions_chosen(), Some(s), "the next clip begins with it there");
        // By its corner it grows.
        let (words, _) = crate::clips::captions::drawn(&d.e.hist.now.clips[0].said.as_ref().unwrap().lines[0], 0, &s);
        let (wide, high) = look::words_size(&words, pic.width(), pic.height());
        let corner = on(s.x, s.y) + vec2(wide, high) / 2.0;
        d.drag(corner, on(s.x, s.y) + vec2(wide, high) * 0.8);
        let big = d.e.hist.now.captions();
        assert!(big.size > s.size * 1.4 && (big.x, big.y) == (s.x, s.y), "{big:?}");
        d.key(Key::Z, Modifiers::COMMAND);
        d.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(d.e.hist.now.captions(), was);
    }

    #[test]
    fn what_is_heard_comes_in_and_is_kept() {
        let path = scratch("heard.mp4");
        reel(&path, 240, 60, 2);
        let mut d = Desk::new(&path);
        d.e.hist.quietly(|e| e.captions = Some(Style::default()));
        let ear = Made(vec![vec![sentence("nice shot there", 0)]]);
        d.e.captions.job = Some((path.clone(), Listening::with(&path, None, move || Ok(Box::new(ear)), || {})));
        d.wait(|e| !e.listening());
        assert_eq!(texts(&d), ["nice shot there"]);
        assert!(d.e.hist.now.clips[0].said.as_ref().unwrap().done && !d.e.hist.can_undo(), "writing them isn't a step to take back");
        d.e.keep_edit();
        assert_eq!(texts(&Desk::new(&path)), ["nice shot there"]);
        // One that fails says why, and isn't tried over and over.
        d.e.captions.job = Some((path.clone(), Listening::with(&path, None, || Err("No engine".into()), || {})));
        d.wait(|e| !e.listening());
        assert_eq!(d.e.captions.failed, Some((path.clone(), "No engine".into())));
        // With the microphone muted there is nothing to show, and it is all there afterwards.
        d.e.hist.now.clips[0].mute.mic = true;
        assert!(!d.e.hist.now.captions_show());
        d.e.hist.now.clips[0].mute.mic = false;
        assert!(d.e.hist.now.captions_show());
        notes::change(&path, |a| *a = Default::default());
    }

    /// Nothing made up: the model is brought in from where it is published, and the editor has the
    /// clip `hear::tests::a_clip_is_heard_and_learned_from` leaves behind listened to by itself.
    /// Set `APPDATA` to an empty folder and `PADLOOM_APART` to say so.
    #[test]
    #[ignore = "downloads a speech model"]
    fn a_model_is_brought_in_and_put_to_work() {
        assert!(std::env::var_os("PADLOOM_APART").is_some(), "this would write to the app's own folder");
        let mut d = Desk::new(&scratch("spoken.mp4"));
        d.e.hist.quietly(|e| e.captions = Some(Style::default()));
        d.e.model = Model::Quick;
        if !Model::Quick.here() {
            hear::bring(Model::Quick, || ());
            let mut parts = Vec::new();
            while let Some((_, part)) = hear::coming() {
                parts.push(part);
                std::thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(hear::trouble(), None);
            assert!(Model::Quick.here() && parts.is_sorted() && parts.len() > 3);
        }
        d.e.posed = false;
        d.wait(|e| e.hist.now.clips[0].said.as_ref().is_some_and(|s| s.done) && !e.listening());
        let all = texts(&d).join(" ");
        println!("{all}");
        assert_eq!(d.e.captions.failed, None);
        assert!(all.starts_with("Nice shot") && all.contains("one more upstairs") || all.contains("One more upstairs"), "{all}");
    }
}
