//! The Siege section's own settings: everything about the panels over the game, on a page of the
//! tracker, in the app and over the game alike. The sections stand on the left, the settings of
//! the one that is open on the right, and a search goes over all of them. What there is to set,
//! what it is called and when it does nothing comes from `siege::table`; only what isn't a single
//! setting (columns, places, sets, facts) has a file of its own here.
//!
//! The page takes whatever room it is given and asks nothing of the window it is in, so that it
//! can stand over the game as well.

use super::theme::*;
use super::tracker_look::*;
use super::tracker_page::Tab;
use super::*;
use crate::siege::cfg::{BoardTab, Cfg, starter};
use crate::siege::preview::Pose;
use crate::siege::show;
use crate::siege::table::{self, Part, Setting};
use eframe::egui::{Align, Align2, FontId, Layout, Rect, Sense, pos2};

mod columns;
mod controls;
mod facts;
mod layout;
mod looks;
mod mine;
mod sets;
#[cfg(test)]
mod tests;

use controls::{as_it_was, cut, dot, heading, link, plain_row, ring, sheet};

/// What the page keeps while Padloom runs.
#[derive(Default)]
pub(super) struct Ui {
    part: Part,
    /// The section the list was last scrolled to.
    in_list: Option<Part>,
    query: String,
    /// The headings whose rarer settings are shown, and whether all of them are everywhere.
    more: Vec<(Part, &'static str)>,
    every: bool,
    /// What was asked for that can't be undone, and waits for a yes.
    sure: Option<Sure>,
    /// What was just done, for a moment.
    said: Option<(String, bool, Instant)>,
    clashes: Vec<(&'static str, &'static str, String)>,
    film: looks::Film,
    /// The page of the report the picture shows, where it isn't the one a section begins with.
    pose: Option<(Part, Pose)>,
    /// The picture is wanted where there is no room beside the settings.
    peek: bool,
    presets: looks::Presets,
    warning: looks::Warning,
    columns: BoardTab,
    lifted: Option<columns::Lifted>,
    layout: layout::State,
    naming: Option<sets::Naming>,
    facts: facts::State,
    mine: mine::State,
    /// Set anew with every picture of the page: a mouse button is held on it, so nothing is
    /// written to the disk yet; a key is being chosen or something written, so that no key does
    /// what it is for.
    held: bool,
    picking: bool,
    writing: bool,
    /// What `siege::show` was told of that last.
    quiet: [(bool, bool); 2],
}

/// What is asked twice.
#[derive(Clone, PartialEq, Debug)]
enum Sure {
    Section(Part),
    All,
    Set(String),
    Places,
}

/// Things to be found that aren't a setting of the list: where they are, and what they do.
const ELSEWHERE: [(Part, &str, &str); 14] = [
    (Part::Columns, "Order and width of the columns", "Which columns the two pages of the scoreboard have, in what order, and how wide."),
    (Part::Columns, "Compact and detailed columns", "Two ready choices of columns to begin from."),
    (Part::Looks, "Presets", "Six ready looks to begin from."),
    (Part::Place, "Monitor", "Which screen the panels are shown on."),
    (Part::Place, "Arrange on screen", "Drag the panels over the game to where you want them."),
    (Part::Sets, "Sets of settings", "Switch between whole sets, and make your own."),
    (Part::Sets, "Export and import", "Give a set to somebody else, or take one from a file."),
    (Part::Account, "Sign in with Discord", "Your Padloom account."),
    (Part::Advanced, "Show every option", "The rarely used ones as well, in all sections."),
    (Part::Advanced, "What you changed", "Every setting that isn't as it was to begin with."),
    (Part::Advanced, "Reset everything", "All the settings of the set in use."),
    (Part::Health, "Copy the diagnostics", "Plain facts about what is going on, without names."),
    (Part::Health, "Refresh data", "Everything that was looked up is looked up anew."),
    (Part::Health, "Reload pictures", "Operators, ranks and maps are read again."),
];

/// The sections as they stand together in the list.
const TOGETHER: [&[Part]; 6] = [
    &[Part::General],
    &[Part::Report, Part::Detail],
    &[Part::Board, Part::Columns, Part::Live, Part::Rounds],
    &[Part::Defuser],
    &[Part::App, Part::People, Part::Account],
    &[Part::Looks, Part::Place, Part::Keys, Part::Touch, Part::Hide, Part::Notes, Part::Speed],
];
const LAST: &[Part] = &[Part::Sets, Part::Advanced, Part::Health];

/// What a section is about, under its name.
fn about(part: Part) -> &'static str {
    match part {
        Part::General => "What is shown over the game at all, and when.",
        Part::Report => "Comes up by itself when a round ends: whom you hurt, and who hurt you.",
        Part::Detail => "The lines of the report, and what opens beside a fight.",
        Part::Board => "Both teams, the bans and the rounds, while its key is held.",
        Part::Columns => "Which columns the scoreboard has, in what order, and how wide.",
        Part::App => "The whole tracker over the game, in a window of its own.",
        Part::Live => "The page of the match you are in.",
        Part::Rounds => "The row of rounds on the scoreboard and in Live Match.",
        Part::Defuser => "Tells you when your team's defuser lies on the ground and nobody picks it up.",
        Part::People => "How players' pages open, and the logo beside those who use Padloom.",
        Part::Account => "Your Padloom account. Everything works without one.",
        Part::Looks => "Sizes, colours and movement of everything over the game.",
        Part::Place => "Where the panels stand, and on which screen.",
        Part::Keys => "Click one, then press the key or button. All of them work in the game.",
        Part::Touch => "What the mouse does on the panels.",
        Part::Hide => "What others don't get to see when you stream or share your screen.",
        Part::Notes => "Short messages over the game.",
        Part::Speed => "How much work the panels may be for your PC.",
        Part::Sets => "Whole sets of these settings to switch between. Nothing of your account is in them.",
        Part::Advanced => "Every option at once, and the way back.",
        Part::Health => "What is going on, for finding out why something doesn't show.",
    }
}

fn part_name(part: Part) -> &'static str {
    tr(Part::NAMES[part.place()])
}

/// The settings of a section by their headings, in the order they stand in the list.
fn by_heading(list: &[&'static Setting]) -> Vec<Vec<&'static Setting>> {
    let mut out: Vec<Vec<&'static Setting>> = Vec::new();
    for s in list {
        match out.iter_mut().find(|g| g[0].part == s.part && g[0].under == s.under) {
            Some(g) => g.push(s),
            None => out.push(vec![s]),
        }
    }
    out
}

fn of_part(part: Part) -> Vec<&'static Setting> {
    table::all().iter().filter(|s| s.part == part).collect()
}

/// Whether anything of a section isn't as it was to begin with.
fn changed(part: Part, c: &mut Cfg, first: &mut Cfg) -> bool {
    let own = match part {
        Part::Columns => c.columns != first.columns,
        Part::Place => c.place != first.place || !c.general.monitor.is_empty(),
        _ => false,
    };
    own || table::all().iter().any(|s| s.part == part && !as_it_was(s, c, first))
}

/// Puts a section back to what it was, with what isn't in the list.
fn put_back(part: Part, c: &mut Cfg, first: &Cfg) {
    of_part(part).iter().for_each(|s| s.reset(c, first));
    match part {
        Part::Columns => c.columns = first.columns.clone(),
        Part::Place => {
            c.place = first.place.clone();
            c.general.monitor.clear();
        }
        _ => {}
    }
}

impl Ui {
    fn seeking(&self) -> bool {
        !self.query.trim().is_empty()
    }

    fn say(&mut self, words: impl Into<String>, bad: bool) {
        self.said = Some((words.into(), bad, Instant::now()));
    }

    fn turn_to(&mut self, part: Part) {
        (self.part, self.sure, self.naming) = (part, None, None);
        self.query.clear();
    }

    /// Turns to the account, from the menu of the application overlay.
    pub(super) fn open_account(&mut self) {
        self.turn_to(Part::Account);
    }

    /// Turns to what streamer mode hides, from a page that is hidden by it.
    pub(super) fn open_privacy(&mut self) {
        self.turn_to(Part::Hide);
    }

    /// Whether a mouse button was held on the page since this was last asked.
    pub(super) fn let_go(&mut self) -> bool {
        !std::mem::take(&mut self.held)
    }

    /// Tells the keys over the game to wait while one is chosen here or something is written, and
    /// that they may go on when that is over or the page isn't shown any more. Once a frame of
    /// either window, Padloom's own or the one over the game; `writes` is what it knows of
    /// fields that aren't on this page.
    pub(super) fn rest(&mut self, over: bool, writes: bool) {
        let mut quiet = self.quiet;
        quiet[over as usize] = (std::mem::take(&mut self.writing) | writes, std::mem::take(&mut self.picking));
        if quiet != self.quiet {
            self.quiet = quiet;
            show::set_typing(quiet[0].0 || quiet[1].0, quiet[0].1 || quiet[1].1);
        }
    }

    /// The window goes away, and with it whatever was being written or chosen.
    pub(super) fn leave(&mut self, over: bool) {
        (self.picking, self.writing) = (false, false);
        self.rest(over, false);
    }

    /// Dev aid: a snapshot of a section ("Appearance"), of a search ("?body"), with more words
    /// after a colon.
    pub(super) fn posed(&mut self, words: &str, c: &mut Cfg) {
        let mut words = words.split(':');
        let which = words.next().unwrap_or("");
        match which.strip_prefix('?') {
            Some(q) => self.query = q.to_string(),
            None => self.part = Part::at(Part::NAMES.iter().position(|n| n.eq_ignore_ascii_case(which)).unwrap_or(0)),
        }
        for w in words {
            match w {
                "more" => self.every = true,
                "peek" => self.peek = true,
                "sure" => self.sure = Some(Sure::Section(self.part)),
                "name" => self.naming = Some(sets::Naming::New(String::new())),
                "play" => self.columns = BoardTab::Play,
                "board" => self.layout.which = crate::siege::cfg::Which::Board,
                "off" => c.report.on = false,
                "clash" => c.keys.live = c.keys.app.clone(),
                "own" => {
                    c.add("Evenings");
                    (c.looks.report.scale, c.looks.blue, c.report.timer) = (1.1, [0x2E, 0x6B, 0x52], true);
                }
                _ => {}
            }
        }
    }
}

impl App {
    /// Turns to the tracker's settings, from wherever that was asked.
    pub(super) fn open_siege_settings(&mut self) {
        (self.page, self.tracker.tab) = (Page::Tracker, Tab::Settings);
    }

    /// The page, in all the room there is.
    pub(super) fn siege_settings(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        let mut st = std::mem::take(&mut self.siege);
        let mut first = starter(&cfg.siege.active);
        let columns = cfg.siege.columns.clone();
        let room = ui.available_rect_before_wrap();
        let side = if room.width() >= 860.0 { 204.0 } else { 180.0 };
        let left = Rect::from_min_max(room.min, pos2(room.left() + side, room.bottom()));
        let right = Rect::from_min_max(pos2(left.right() + 22.0, room.top()), room.max);
        let mut list = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Min)).id_salt("siege-parts"));
        sections(&mut list, &mut cfg.siege, &mut first, &mut st);
        // Each section is scrolled on its own, and the search is another.
        let here = if st.seeking() { usize::MAX } else { st.part.place() };
        let mut page = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(Layout::top_down(Align::Min)).id_salt(("siege-part", here)));
        self.siege_part(&mut page, cfg, &mut first, &mut st);
        ui.advance_cursor_after_rect(room);

        columns::follow(&columns, &mut cfg.siege.columns);
        st.held |= ui.input(|i| i.pointer.any_down());
        // Once another window is in front, nothing is written or chosen here, whatever still
        // has the cursor in it.
        let front = ui.input(|i| i.focused);
        (st.writing, st.picking) = (front && ui.ctx().wants_keyboard_input(), front && st.picking);
        self.siege = st;
    }

    /// What is open: a section, or what was found.
    fn siege_part(&mut self, ui: &mut egui::Ui, cfg: &mut Config, first: &mut Cfg, st: &mut Ui) {
        let part = st.part;
        header(ui, &mut cfg.siege, first, st);
        self.siege_sure(ui, &mut cfg.siege, first, st);
        if st.seeking() {
            page_scroll(ui, |ui| found(ui, &mut cfg.siege, first, st));
            return;
        }
        let film = looks::shows(part);
        let beside = film && ui.available_width() >= looks::BESIDE && looks::beside(part);
        if !beside {
            // Where the page is high enough the picture stays while the settings are scrolled.
            let stays = film && st.peek && ui.available_height() >= 620.0;
            if stays {
                let high = (ui.available_height() * 0.6).min(620.0);
                looks::preview(ui, part, &cfg.siege, st, vec2(ui.available_width(), high));
                ui.add_space(6.0);
            }
            page_scroll(ui, |ui| {
                if film && st.peek && !stays {
                    looks::preview(ui, part, &cfg.siege, st, vec2(ui.available_width(), 330.0));
                    ui.add_space(GAP + 12.0);
                }
                self.siege_body(ui, cfg, first, st);
            });
            return;
        }
        let room = ui.available_rect_before_wrap();
        let wide = (room.width() * 0.44).clamp(320.0, 408.0);
        let near = Rect::from_min_max(pos2(room.right() - wide, room.top()), room.max);
        let mut settings = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(room.min, pos2(near.left() - 24.0, room.bottom()))).layout(Layout::top_down(Align::Min)));
        page_scroll(&mut settings, |ui| self.siege_body(ui, cfg, first, st));
        let mut picture = ui.new_child(egui::UiBuilder::new().max_rect(near).layout(Layout::top_down(Align::Min)));
        looks::preview(&mut picture, part, &cfg.siege, st, near.size());
        ui.advance_cursor_after_rect(room);
    }

    /// The section itself: first what isn't a single setting, then the settings of the list.
    fn siege_body(&mut self, ui: &mut egui::Ui, cfg: &mut Config, first: &mut Cfg, st: &mut Ui) {
        let owner = self.hwnd.load(Ordering::Relaxed);
        match st.part {
            Part::Account => self.account_part(ui, cfg),
            Part::Columns => {
                columns::show(ui, &mut cfg.siege, first, st);
                return;
            }
            Part::Looks => looks::presets(ui, &mut cfg.siege, st),
            Part::Defuser => looks::warning(ui, &cfg.siege, st),
            Part::Place => {
                layout::show(ui, &mut cfg.siege, first, st);
                return;
            }
            Part::Sets => sets::show(ui, &mut cfg.siege, st, owner),
            Part::Advanced => advanced(ui, &mut cfg.siege, first, st),
            Part::Health => {
                // What is somebody's, so that it can be kept out of the list.
                let me = cfg.tracker.me();
                let who = crate::account::look().account;
                let private = me.iter().chain(&cfg.tracker.recent).flat_map(|p| [p.username.clone(), p.id.clone(), p.user_id.clone()]).chain(who.into_iter().flat_map(|a| [a.id, a.name, a.shown])).collect();
                facts::show(ui, &mut cfg.siege, st, private, me.is_some());
            }
            _ => {}
        }
        for list in by_heading(&of_part(st.part)) {
            controls::group(ui, &list, &mut cfg.siege, first, st);
            if list[0].under == "Overlay Presence" {
                presence(ui, &mut cfg.siege, first);
            }
        }
        ui.add_space(8.0);
    }

    /// Who is signed in, with the way in and out, and the profiles they have claimed.
    fn account_part(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        self.account_card(ui);
        ui.add_space(GAP);
        self.mine_part(ui, cfg);
    }

    /// The second question, and what a yes does.
    fn siege_sure(&mut self, ui: &mut egui::Ui, c: &mut Cfg, first: &mut Cfg, st: &mut Ui) {
        let Some(sure) = st.sure.clone() else { return };
        let (asks, does) = match &sure {
            Sure::Section(p) => (tf!("Put everything under {} back to how it was to begin with?", part_name(*p)), "Reset this section"),
            Sure::All => (tf!("Put every setting of the set “{}” back to how it was to begin with? Your other sets stay as they are.", sets::said(&c.active)), "Reset everything"),
            Sure::Set(name) => (tf!("Delete the set “{}”? This can't be undone.", name), "Delete"),
            Sure::Places => (tr("Put all three panels back to where they stood to begin with?").to_string(), "Reset the layout"),
        };
        let p = pal();
        egui::Frame::none().fill(p.card).stroke(Stroke::new(1.0_f32, lerp_color(p.border, p.danger, 0.6))).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::symmetric(14.0, 10.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let no = ui.add(ghost_button("Cancel"));
                    ring(ui, &no, 9.0);
                    let yes = ui.add(egui::Button::new(bold(plain(tr(does))).color(if p.light { p.danger } else { lerp_color(p.danger, Color32::WHITE, 0.25) })).fill(p.danger.gamma_multiply(0.16)).stroke(Stroke::new(1.0_f32, p.danger.gamma_multiply(0.6))).rounding(Rounding::same(8.0)).min_size(vec2(0.0, CTL_H)));
                    ring(ui, &yes, 9.0);
                    ui.add_space(10.0);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(plain(asks).size(13.0).color(ink())).wrap()));
                    if yes.clicked() {
                        st.sure = None;
                        match sure {
                            Sure::Section(p) => {
                                put_back(p, c, first);
                                st.say(tf!("{} is back to how it was", part_name(p)), false);
                            }
                            Sure::All => {
                                c.reset();
                                c.general.monitor.clear();
                                st.say(tr("Everything is back to how it was"), false);
                            }
                            Sure::Set(name) => sets::delete(c, &name),
                            Sure::Places => {
                                put_back(Part::Place, c, first);
                                st.say(tr("The panels are back in their places"), false);
                            }
                        }
                    } else if no.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        st.sure = None;
                    }
                });
            });
        });
        ui.add_space(GAP);
    }
}

/// Under the settings of the logos: whether yours is seen right now, and the way back to how
/// they looked.
fn presence(ui: &mut egui::Ui, c: &mut Cfg, first: &Cfg) {
    crate::claims::freshen(ui.ctx());
    let held = crate::claims::look();
    let lacks = || crate::siege::presence::lacks(c.presence.share, crate::account::look().account.is_some(), held.known.then_some(!held.claims.is_empty()));
    // How it goes in the match being played, or what is missing before there is one.
    if let Some((says, bad)) = crate::siege::presence::says().or_else(|| lacks().map(|l| (l, true))) {
        note(ui, says, if bad { gold() } else { win() });
        ui.add_space(4.0);
    }
    if c.presence.size != first.presence.size && link(ui, "Reset how the logo looks") {
        c.presence.size = first.presence.size;
    }
}

/// The search and the sections under each other.
fn sections(ui: &mut egui::Ui, c: &mut Cfg, first: &mut Cfg, st: &mut Ui) {
    let hint = plain(tr("Search settings")).color(faint());
    let field = ui.add(egui::TextEdit::singleline(&mut st.query).hint_text(hint).desired_width(f32::INFINITY).margin(egui::Margin { left: 10.0, right: 26.0, top: 7.0, bottom: 7.0 }).char_limit(60));
    if st.seeking() {
        let r = ui.interact(Rect::from_center_size(pos2(ui.max_rect().right() - 15.0, field.rect.center().y), vec2(22.0, 22.0)), ui.id().with("clear"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().text(r.rect.center(), Align2::CENTER_CENTER, "×", FontId::proportional(16.0), if r.hovered() { ink() } else { muted() });
        if r.clicked() || (field.has_focus() || field.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            st.query.clear();
        }
    }
    if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
        field.request_focus();
    }
    ui.add_space(8.0);
    let foot = 34.0;
    let room = ui.available_rect_before_wrap();
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(room.min, pos2(room.right() + 14.0, room.bottom() - foot))).layout(Layout::top_down(Align::Min)));
    // The lines keep their room whatever the height there is: a list too long for it scrolls.
    let list = egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut inner, |ui| {
        const APART: f32 = 8.0;
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.set_max_width(room.width());
        for (n, together) in TOGETHER.iter().copied().chain([LAST]).enumerate() {
            if n > 0 {
                ui.add_space(APART);
                let r = ui.available_rect_before_wrap();
                ui.painter().hline(r.left() + 12.0..=r.right() - 12.0, r.top(), Stroke::new(1.0_f32, line().gamma_multiply(0.7)));
                ui.add_space(APART);
            }
            for &part in together {
                section(ui, part, changed(part, c, first), st);
            }
        }
    });
    edge_fades(ui, &list, pal().bg);
    let under = Rect::from_min_max(pos2(room.left() + 12.0, room.bottom() - foot + 14.0), room.max);
    let mut under = ui.new_child(egui::UiBuilder::new().max_rect(under).layout(Layout::left_to_right(Align::Min)));
    if link(&mut under, "Reset everything") {
        st.sure = Some(Sure::All);
    }
}

fn section(ui: &mut egui::Ui, part: Part, changed: bool, st: &mut Ui) {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let (on, p) = (st.part == part && !st.seeking(), pal());
    if on && std::mem::replace(&mut st.in_list, Some(part)) != Some(part) || response.gained_focus() {
        ui.scroll_to_rect(r.expand(12.0), None);
    }
    if on || response.hovered() {
        ui.painter().rect_filled(r, Rounding::same(8.0), if on { p.accent_dim } else { p.card });
    }
    if response.has_focus() {
        ui.painter().rect_stroke(r.shrink(1.0), Rounding::same(8.0), Stroke::new(1.5_f32, p.accent));
    }
    let colour = if on || response.hovered() { ink() } else { muted() };
    cut(ui, pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, part_name(part).to_string(), FontId::proportional(14.0), colour, r.width() - 32.0);
    if changed {
        dot(ui.painter(), pos2(r.right() - 11.0, r.center().y), if on { ink() } else { faint() });
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if changed { response.on_hover_text(tx("Something here was changed")) } else { response };
    if response.clicked() {
        st.turn_to(part);
    }
}

/// The name of what is open and what goes with all of it.
fn header(ui: &mut egui::Ui, c: &mut Cfg, first: &mut Cfg, st: &mut Ui) {
    let (name, says) = if st.seeking() { (tr("Search"), "") } else { (part_name(st.part), about(st.part)) };
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !st.seeking() {
                let other = changed(st.part, c, first);
                if other && link(ui, "Reset this section") {
                    st.sure = Some(Sure::Section(st.part));
                }
                if looks::shows(st.part) && !(looks::beside(st.part) && ui.max_rect().width() >= looks::BESIDE) {
                    ui.add_space(if other { 8.0 } else { 0.0 });
                    if link(ui, if st.peek { "Hide the preview" } else { "Show a preview" }) {
                        st.peek = !st.peek;
                    }
                }
            }
            if let Some((words, bad, at)) = &st.said {
                let left = Duration::from_secs(if *bad { 9 } else { 5 }).saturating_sub(at.elapsed());
                if left.is_zero() {
                    st.said = None;
                } else {
                    ui.add_space(10.0);
                    ui.add(egui::Label::new(plain(words.as_str()).size(12.5).color(if *bad { gold() } else { win() })).truncate());
                    ui.ctx().request_repaint_after(left);
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.label(din(plain(name)).size(20.0).color(ink())));
        });
    });
    if !says.is_empty() {
        note(ui, tr(says), muted());
    }
    ui.add_space(10.0);
}

/// What a search found, by section, with the settings themselves.
fn found(ui: &mut egui::Ui, c: &mut Cfg, first: &mut Cfg, st: &mut Ui) {
    let (list, other) = search(&st.query);
    if list.is_empty() && other.is_empty() {
        note(ui, tr("Nothing here is called that. Try another word, like “size”, “key” or “name”."), muted());
        return;
    }
    let mut parts: Vec<Part> = Vec::new();
    for p in list.iter().map(|s| s.part).chain(other.iter().map(|o| o.0)) {
        if !parts.contains(&p) {
            parts.push(p);
        }
    }
    let mut go = None;
    // Enter in the field goes to where the first of them is.
    if ui.input(|i| i.key_pressed(egui::Key::Enter)) && ui.memory(|m| m.focused().is_none()) {
        go = parts.first().copied();
    }
    for part in parts {
        ui.horizontal(|ui| {
            ui.label(din(plain(part_name(part))).size(SECTION).color(ink()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if link(ui, "Open this section") {
                    go = Some(part);
                }
            });
        });
        ui.add_space(4.0);
        let there: Vec<_> = other.iter().filter(|o| o.0 == part).collect();
        if !there.is_empty() {
            sheet(ui, |ui| {
                for (n, o) in there.iter().enumerate() {
                    if n > 0 {
                        controls::hair(ui);
                    }
                    plain_row(ui, o.1, o.2, 100.0, |ui| {
                        if ui.add(ghost_button("Go there")).clicked() {
                            go = Some(part);
                        }
                    });
                }
            });
        }
        let own: Vec<&Setting> = list.iter().copied().filter(|s| s.part == part).collect();
        for group in by_heading(&own) {
            controls::group(ui, &group, c, first, st);
        }
    }
    if let Some(part) = go {
        st.turn_to(part);
    }
}

type Elsewhere = (Part, &'static str, &'static str);

/// Everything with every word of a search in it: the settings, and what else the page has.
fn search(words: &str) -> (Vec<&'static Setting>, Vec<Elsewhere>) {
    let asked: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let has = |o: &Elsewhere| {
        let hay = [o.1, o.2, Part::NAMES[o.0.place()]].iter().flat_map(|t| [t.to_lowercase(), tr(t).to_lowercase()]).collect::<Vec<_>>().join("\n");
        !asked.is_empty() && asked.iter().all(|w| hay.contains(w.as_str()))
    };
    (table::find(words, &|t| tr(t)), ELSEWHERE.iter().copied().filter(has).collect())
}

/// Every option at once, what was changed, and the way back.
fn advanced(ui: &mut egui::Ui, c: &mut Cfg, first: &mut Cfg, st: &mut Ui) {
    sheet(ui, |ui| {
        plain_row(ui, "Show every option", "The rarely used ones as well, in all sections, until Padloom is closed.", 44.0, |ui| {
            let r = toggle(ui, &mut st.every);
            ring(ui, &r, 12.0);
        });
    });
    let mut other: Vec<&'static Setting> = table::all().iter().filter(|s| !as_it_was(s, c, first)).collect();
    heading(ui, "What you changed");
    let columns = c.columns.career != first.columns.career || c.columns.play != first.columns.play;
    if other.is_empty() && !columns {
        note(ui, tr("Nothing: every setting is as it was to begin with."), muted());
        ui.add_space(GAP);
    } else {
        note(ui, tf!("Compared with the set “{}” as it was to begin with.", ts(if crate::siege::cfg::STARTERS.contains(&c.active.as_str()) { c.active.as_str() } else { "Default" })), muted());
        ui.add_space(6.0);
        if columns {
            sheet(ui, |ui| {
                plain_row(ui, "Scoreboard Columns", "Their order, their widths, or which of them there are.", 100.0, |ui| {
                    if ui.add(ghost_button("Go there")).clicked() {
                        st.turn_to(Part::Columns);
                    }
                })
            });
        }
        // The section goes with the heading, since they stand together here.
        other.sort_by_key(|s| s.part.place());
        for list in by_heading(&other) {
            let s = list[0];
            ui.label(bold(plain(if s.under.is_empty() { part_name(s.part).to_string() } else { format!("{} · {}", part_name(s.part), tr(s.under)) })).size(12.5).color(muted()));
            ui.add_space(4.0);
            sheet(ui, |ui| {
                for (n, s) in list.iter().enumerate() {
                    if n > 0 {
                        controls::hair(ui);
                    }
                    controls::row(ui, s, c, first, st, true);
                }
            });
        }
    }
    heading(ui, "Start over");
    sheet(ui, |ui| {
        plain_row(ui, "The places of the panels", "All three go back to where they stood to begin with.", 150.0, |ui| {
            if ui.add(ghost_button("Reset the layout")).clicked() {
                st.sure = Some(Sure::Places);
            }
        });
        controls::hair(ui);
        plain_row(ui, "Everything", "All the settings of the set in use. Your other sets stay as they are.", 150.0, |ui| {
            if ui.add(ghost_button("Reset everything")).clicked() {
                st.sure = Some(Sure::All);
            }
        });
    });
}
