//! Signing in, on the Settings page, and the Admin tab of Padloom's maker: a search over Siege
//! players and Padloom accounts, with what can be done about each.
//!
//! The Admin tab is in English only: nobody else is shown it. What it asks for is refused by
//! padloom.app to anyone who isn't an admin there (worker/admin.js), tab or no tab.

use super::theme::{card, display, figures, ghost_button, lerp_color, page_frame, page_scroll, pal, primary_button, rt, section_title, segmented, semibold, setting_row, toggle_row, ts, CTL_H};
use super::tracker_look::{bold, chip, dress, faint, gold, ink, line, loss, muted, note, num, plain, two_lines, win};
use super::tracker_page::PLATFORMS;
use super::tracker_people::portrait;
use super::{App, Page};
use crate::account::{self, Account};
use crate::model::{Config, Player};
use crate::{avatars, tracker, ubisoft};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Key, Layout, Rect, Rounding, Sense, Stroke};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Something asked of padloom.app off to the side, and its answer once it is in.
struct Job(Arc<Mutex<Option<Result<Value, String>>>>);

impl Job {
    fn new(ctx: &egui::Context, path: String, body: Option<Value>) -> Self {
        Self::of(ctx, move || account::call(&path, body).map_err(|(status, kind)| problem(status, &kind)))
    }

    fn of(ctx: &egui::Context, work: impl FnOnce() -> Result<Value, String> + Send + 'static) -> Self {
        let slot = Arc::new(Mutex::new(None));
        let (to, ctx) = (slot.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("padloom-admin".into()).spawn(move || {
            let got = work();
            *to.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
            ctx.request_repaint();
        });
        Job(slot)
    }

    fn done(&self) -> Option<Result<Value, String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

fn problem(status: u16, kind: &str) -> String {
    match (status, kind) {
        (0, _) => "Couldn't reach padloom.app. Check the internet connection.",
        (401 | 404, "signed_out" | "not_found") => "padloom.app says this account isn't an admin.",
        (429, _) => "Too many at once. Try again in a minute.",
        _ => "padloom.app couldn't do that. Try again.",
    }
    .into()
}

/// What stats.cc said when it was asked and had no answer to give.
fn stats_problem(kind: &str) -> &'static str {
    match kind {
        "unknown_profile" => "stats.cc doesn't know this player any more, so they are off the list.",
        "quota_exceeded" => "stats.cc's look-ups are used up for now.",
        "rate_limited" => "Too many look-ups at once. Try again in a minute.",
        _ => "stats.cc couldn't answer.",
    }
}

#[derive(Default)]
pub(super) struct Ui {
    query: String,
    platform: usize,
    searching: Option<Job>,
    /// What was searched for, and what was found.
    asked: Option<(usize, String)>,
    found: Option<Value>,
    problem: Option<String>,
    counts: Option<Value>,
    counting: Option<Job>,
    counted: Option<Instant>,
    /// Adding new players to the site's list: from the console leaderboards or the PC ones, and what came of it.
    console: bool,
    gathering: Option<Job>,
    gathered: Option<(String, bool)>,
    /// Whose options are open.
    open: Option<String>,
    doing: Option<(String, &'static str, Job)>,
    /// What came of the last thing done, and to whom.
    said: Option<(String, String, bool)>,
    /// Deleting was pressed once, and waits for a second press.
    sure: Option<String>,
    /// Who says a claimed profile is theirs, and what is being done about one of them.
    disputes: Vec<Value>,
    reading: Option<Job>,
    ruling: Option<(u64, Job)>,
    ruled: Option<(String, bool)>,
    /// The claim that taking away was pressed once for.
    unsure: Option<u64>,
    ubisoft: Ubisoft,
}

/// The Ubisoft account that friend requests go to: how padloom.app says it is, and signing in to it.
#[derive(Default)]
struct Ubisoft {
    /// Nothing until padloom.app has said so, which one that knows no such account never does.
    about: Value,
    email: String,
    password: String,
    /// The login isn't to be saved.
    once: bool,
    /// What a two-step code is to go with, and the code.
    ticket: Option<String>,
    code: String,
    doing: Option<Job>,
    said: Option<(String, bool)>,
}

/// Goes on with what Ubisoft said: padloom.app is given what it is for. An account that wants a
/// two-step code can't be signed back in to without one, so its login isn't sent anywhere.
fn on_from(next: Result<ubisoft::Next, &'static str>, login: Option<(String, String)>) -> Result<Value, String> {
    match next? {
        ubisoft::Next::Code(ticket) => Ok(json!({ "code": ticket })),
        ubisoft::Next::Done(given) => account::call("/api/admin/claims", Some(match login {
            Some((email, password)) => ubisoft::with_login(given, &email, &password),
            None => given,
        }))
        .map_err(|(status, kind)| problem(status, &kind)),
    }
}

/// Why padloom.app didn't take the account.
fn ubisoft_problem(kind: &str) -> &'static str {
    match kind {
        "refused" => "Ubisoft signed you in, but wouldn't let padloom.app go on with it. Try again.",
        "friends" => "Ubisoft signed you in, but wouldn't show padloom.app this account's friend requests.",
        "limited" => "Ubisoft says that was too many tries. Wait a while, then try again.",
        _ => "padloom.app couldn't reach Ubisoft. Try again.",
    }
}

/// Why the login wasn't saved, though the account is signed in.
fn unsaved(kind: &str) -> &'static str {
    match kind {
        "code" => "Signed in, but the login wasn't saved: Ubisoft asks for a two-step code, which only you can give.",
        "blocked" => "Signed in, but the login wasn't saved: Ubisoft doesn't let padloom.app sign in with it.",
        "refused" => "Signed in, but the login wasn't saved: Ubisoft didn't take it from padloom.app.",
        _ => "Signed in, but the login wasn't saved: Ubisoft couldn't check it just now. Sign out and in again later to save it.",
    }
}

impl Ubisoft {
    /// Takes in what came of signing in or out.
    fn hear(&mut self, got: Result<Value, String>) {
        match got {
            Err(why) => self.said = Some((why, true)),
            Ok(v) => {
                if let Some(ticket) = v["code"].as_str() {
                    self.ticket = Some(ticket.into());
                    return;
                }
                *self = Ubisoft { email: std::mem::take(&mut self.email), once: self.once, about: std::mem::take(&mut self.about), ..Default::default() };
                if v["ok"].as_bool() != Some(true) {
                    self.said = Some((ubisoft_problem(v["problem"].as_str().unwrap_or("")).into(), true));
                } else {
                    self.said = v["unsaved"].as_str().map(|why| (unsaved(why).into(), true));
                    self.about = if v["on"].is_boolean() { v } else { json!({ "on": false }) };
                }
            }
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section_title(ui, "Claiming by friend request");
        let on = self.about["on"].as_bool() == Some(true);
        let name = self.about["name"].as_str().unwrap_or("").to_string();
        let free = self.doing.is_none();
        if on {
            setting_row(ui, &format!("Signed in to Ubisoft as {name}"), "Whoever claims a profile sends this account a friend request. padloom.app looks for it by itself, also while your PC is off", |ui| {
                if ui.add_enabled(free, ghost_button("Sign out of Ubisoft")).on_hover_text("Nobody can claim a profile this way then, and a saved login is deleted").clicked() {
                    self.said = None;
                    self.doing = Some(Job::new(ctx, "/api/admin/claims".into(), Some(json!({ "do": "ubisoft", "out": true }))));
                }
                if !free {
                    ui.spinner();
                }
            });
            let saved = self.about["saved"].as_bool() == Some(true);
            note(ui, if saved { "The login is saved. If Ubisoft signs the account out, padloom.app signs back in by itself." } else { "The login isn't saved. If Ubisoft signs the account out, you have to sign in here again." }, muted());
            if self.about["problem"].is_string() {
                note(ui, "Ubisoft couldn't be reached the last time. padloom.app tries again by itself.", gold());
            }
        } else {
            if self.about["saved"].as_bool() == Some(true) {
                note(ui, format!("Ubisoft has signed {name} out and doesn't take the saved login just now. padloom.app keeps trying. You can also sign in here."), gold());
                if ui.add_enabled(free, ghost_button("Delete the saved login")).clicked() {
                    self.said = None;
                    self.doing = Some(Job::new(ctx, "/api/admin/claims".into(), Some(json!({ "do": "ubisoft", "out": true }))));
                }
            } else {
                match self.about["problem"].as_str() {
                    Some("code") => note(ui, format!("Ubisoft has signed {name} out and wants a two-step code. Sign in again, so that people can claim their profiles."), gold()),
                    Some(_) => note(ui, format!("Ubisoft has signed {name} out. Sign in again, so that people can claim their profiles."), gold()),
                    None => {}
                }
            }
            note(ui, "Sign in to the Ubisoft account that people should send their friend request to. They are shown its name.", muted());
            ui.add_space(4.0);
            let mut go = false;
            let field = |ui: &mut egui::Ui, text: &mut String, hint: &str, wide: f32, hidden: bool| {
                let typed = ui.add_enabled(free, egui::TextEdit::singleline(text).password(hidden).hint_text(plain(hint).color(faint())).desired_width(wide).margin(egui::Margin::symmetric(10.0, 7.0)).char_limit(128));
                typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(ticket) = self.ticket.clone() {
                    go |= field(ui, &mut self.code, "Two-step code", 150.0, false);
                    let ready = free && self.code.trim().len() >= 4;
                    go |= ui.add_enabled(ready, primary_button("Continue")).clicked();
                    if ui.add_enabled(free, ghost_button("Cancel")).clicked() {
                        (self.ticket, self.code, self.said) = (None, String::new(), None);
                    } else if go && ready {
                        let code = std::mem::take(&mut self.code);
                        self.said = None;
                        self.doing = Some(Job::of(ctx, move || on_from(ubisoft::with_code(&ticket, &code), None)));
                    }
                } else {
                    go |= field(ui, &mut self.email, "Ubisoft email", 240.0, false);
                    go |= field(ui, &mut self.password, "Password", 190.0, true);
                    let ready = free && self.email.contains('@') && !self.password.is_empty();
                    go |= ui.add_enabled(ready, primary_button("Sign in to Ubisoft")).clicked();
                    if go && ready {
                        let (email, password) = (self.email.clone(), std::mem::take(&mut self.password));
                        self.said = None;
                        let save = !self.once;
                        self.doing = Some(Job::of(ctx, move || on_from(ubisoft::sign_in(&email, &password), save.then_some((email, password)))));
                    }
                }
                if !free {
                    ui.spinner();
                }
            });
            if self.ticket.is_some() {
                note(ui, "Ubisoft wants the code it sent you, or the one your authenticator app shows. With two-step on, padloom.app can't sign back in by itself, so the login isn't saved.", muted());
            } else {
                ui.add_space(4.0);
                let says = if self.once { "Your password only goes to Ubisoft. If the account gets signed out, you have to sign in here again" } else { "padloom.app keeps the email and password encrypted, and signs back in by itself. Signing out here deletes them" };
                let mut save = !self.once;
                toggle_row(ui, "Save the login", says, &mut save);
                self.once = !save;
            }
        }
        if let Some((words, bad)) = &self.said {
            note(ui, words.as_str(), if *bad { gold() } else { win() });
        }
    }
}

/// One thing that can be done about someone.
struct Choice {
    act: &'static str,
    label: &'static str,
    hint: &'static str,
}

const fn choice(act: &'static str, label: &'static str, hint: &'static str) -> Choice {
    Choice { act, label, hint }
}

/// What can be done about a Siege player, by where they stand.
fn for_player(state: &str) -> Vec<Choice> {
    let refresh = choice("refresh", "Refresh", "Gets their name and level from stats.cc now. One look-up");
    let hide = choice("hide", "Hide from Padloom", "Off the list, and Padloom won't open their profile for anyone. For someone who asks not to be shown");
    match state {
        "listed" => vec![choice("open", "Open profile", "Their stats, on the Tracker tab"), refresh, choice("remove", "Take off the list", "Nobody finds them by searching, and they aren't added again. Their profile still opens by its exact name"), hide],
        "out" => vec![choice("open", "Open profile", "Their stats, on the Tracker tab"), choice("allow", "Put back on the list", "They can be found by searching again. One look-up"), hide],
        _ => vec![choice("allow", "Show again", "Back on the list, and their profile opens. One look-up")],
    }
}

/// What came of asking the site for new players, and whether something was wrong.
fn gathered(v: &Value) -> (String, bool) {
    let (added, asks) = (tracker::n(&v["added"]) as u64, tracker::n(&v["asks"]) as u64);
    let mut words = match added {
        0 => "Nobody new this time.".to_string(),
        1 => "Added 1 new player.".to_string(),
        _ => format!("Added {} new players.", num(added as f64)),
    };
    words += &format!(" It took {asks} look-up{}.", if asks == 1 { "" } else { "s" });
    let more = match v["problem"].as_str() {
        Some(kind) => stats_problem(kind),
        None if v["full"].as_bool() == Some(true) => "The site has taken in all it can for today. Try again tomorrow.",
        None if added == 0 => "Press again to go further down the leaderboards.",
        None => return (words, false),
    };
    (format!("{words} {more}"), added == 0)
}

fn for_account(blocked: bool, sessions: u64) -> Vec<Choice> {
    let mut all = Vec::new();
    if sessions > 0 {
        all.push(choice("leave", "Sign out everywhere", "They can sign in again"));
    }
    all.push(if blocked { choice("unblock", "Unblock", "They can sign in again") } else { choice("block", "Block", "Signs them out, and they can't sign in again until you unblock them") });
    all.push(choice("delete", "Delete account", if blocked { "Deletes what padloom.app keeps about them, the block with it. This can't be undone" } else { "Deletes what padloom.app keeps about them. They could sign in again as someone new. This can't be undone" }));
    all
}

/// Someone's Discord picture in a square, or their initial.
pub(super) fn face(ui: &egui::Ui, r: Rect, id: &str, avatar: &str, name: &str) {
    let round = Rounding::same((r.width() * 0.2).clamp(5.0, 13.0));
    let hidden = super::veil::hides(|h| h.discord);
    match avatars::discord(ui.ctx(), id, if hidden { "" } else { avatar }, r.width()) {
        Some(t) => egui::Image::from_texture((t.id(), r.size())).rounding(round).paint_at(ui, r),
        None => {
            ui.painter().rect_filled(r, round, lerp_color(pal().card_hi, pal().accent, 0.18));
            let first: String = if hidden { "?".into() } else { name.chars().take(1).flat_map(char::to_uppercase).collect() };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, first, FontId::new(r.height() * 0.44, display()), ink());
        }
    }
}

/// A row that opens to show what can be done. `state` is said at its right.
fn row(ui: &mut egui::Ui, open: bool, picture: impl FnOnce(&egui::Ui, Rect), name: &str, under: &str, state: (&str, Color32)) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if open || response.hovered() {
        ui.painter().rect_filled(r, Rounding::same(8.0), pal().card_hi);
    }
    let at = Rect::from_center_size(pos2(r.left() + 32.0, r.center().y - 1.0), vec2(44.0, 44.0));
    picture(ui, at);
    let tip = r.right_center() - vec2(18.0, 0.0);
    let way = if open { -1.0 } else { 1.0 };
    ui.painter().add(egui::Shape::line(vec![tip + vec2(-4.0, -2.0 * way), tip + vec2(0.0, 2.0 * way), tip + vec2(4.0, -2.0 * way)], Stroke::new(1.5_f32, muted())));
    let inside = Rect::from_min_max(pos2(at.right() + 12.0, r.top()), pos2(tip.x - 16.0, r.bottom()));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inside).layout(Layout::right_to_left(Align::Center)));
    chip(&mut c, state.0, state.1);
    c.add_space(8.0);
    c.with_layout(Layout::left_to_right(Align::Center), |ui| two_lines(ui, bold(plain(name)).size(14.5).color(ink()), plain(under).size(12.0).color(muted())));
    response.clicked()
}

fn hair_line(ui: &mut egui::Ui) {
    let r = ui.cursor();
    ui.painter().hline(r.left()..=r.left() + ui.available_width(), r.top(), Stroke::new(1.0_f32, line()));
    ui.add_space(8.0);
}

impl Ui {
    fn search(&mut self, ctx: &egui::Context) {
        let name = tracker::clean_name(&self.query);
        if name.is_empty() {
            return;
        }
        let path = format!("/api/admin/search?platform={}&name={}", PLATFORMS[self.platform.min(2)].0, name.replace(' ', "%20"));
        (self.asked, self.searching) = (Some((self.platform, name)), Some(Job::new(ctx, path, None)));
        (self.problem, self.open, self.said, self.sure) = (None, None, None, None);
    }

    /// Takes in whatever has been answered.
    fn hear(&mut self, ctx: &egui::Context) {
        if let Some(got) = self.searching.as_ref().and_then(Job::done) {
            self.searching = None;
            match got {
                Ok(v) => {
                    // The only one found is the one meant.
                    let ids: Vec<&str> = ["players", "accounts"].iter().filter_map(|k| v[*k].as_array()).flatten().filter_map(|p| p["id"].as_str()).collect();
                    self.open = (ids.len() == 1).then(|| ids[0].to_string());
                    self.found = Some(v);
                }
                Err(why) => (self.found, self.problem) = (None, Some(why)),
            }
            self.counted = None;
        }
        if let Some(got) = self.counting.as_ref().and_then(Job::done) {
            self.counting = None;
            if let Ok(v) = got {
                self.counts = Some(v);
            }
        }
        if let Some(got) = self.gathering.as_ref().and_then(Job::done) {
            self.gathering = None;
            self.gathered = Some(got.map_or_else(|why| (why, true), |v| gathered(&v)));
            tracker::forget_searches();
            self.counted = None;
        }
        if self.counting.is_none() && self.counted.is_none_or(|at| at.elapsed().as_secs() > 60) {
            self.counted = Some(Instant::now());
            self.counting = Some(Job::new(ctx, "/api/admin".into(), None));
            self.reading = Some(Job::new(ctx, "/api/admin/claims".into(), None));
        }
        if let Some(got) = self.reading.as_ref().and_then(Job::done) {
            self.reading = None;
            // A site that doesn't know of claims yet has none to look at.
            let v = got.unwrap_or_default();
            self.disputes = v["disputes"].as_array().cloned().unwrap_or_default();
            if self.ubisoft.doing.is_none() {
                self.ubisoft.about = v["ubisoft"].clone();
            }
        }
        if let Some(got) = self.ubisoft.doing.as_ref().and_then(Job::done) {
            self.ubisoft.doing = None;
            self.ubisoft.hear(got);
        }
        if let Some(got) = self.ruling.as_ref().and_then(|r| r.1.done()) {
            self.ruling = None;
            self.ruled = Some(match got {
                Ok(v) if v["ok"].as_bool() == Some(true) => ("Done.".into(), false),
                Ok(_) => ("That didn't work. It may have been dealt with already.".into(), true),
                Err(why) => (why, true),
            });
            self.counted = None;
        }
        if let Some(got) = self.doing.as_ref().and_then(|(_, _, job)| job.done()) {
            let Some((id, act, _)) = self.doing.take() else { return };
            self.said = Some(match got {
                Err(why) => (id, why, true),
                Ok(v) => {
                    tracker::forget_searches();
                    self.settle(&id, act, &v)
                }
            });
        }
    }

    /// Shows what was done in the list, without searching again.
    fn settle(&mut self, id: &str, act: &str, v: &Value) -> (String, String, bool) {
        let ok = v["ok"].as_bool() == Some(true);
        let list = |found: &mut Option<Value>, k: &str| found.as_mut().and_then(|f| f[k].as_array_mut()).map(std::mem::take).unwrap_or_default();
        let (mut players, mut accounts) = (list(&mut self.found, "players"), list(&mut self.found, "accounts"));
        if let Some(p) = players.iter_mut().find(|p| p["id"] == id) {
            match act {
                "remove" if ok => p["state"] = json!("out"),
                "hide" if ok => p["state"] = json!("hidden"),
                "refresh" | "allow" if v["player"].is_object() => *p = v["player"].clone(),
                "allow" if ok => p["state"] = json!("listed"),
                _ => {}
            }
        }
        if let Some(a) = accounts.iter_mut().find(|a| a["id"] == id).filter(|_| ok) {
            match act {
                "leave" => a["sessions"] = json!(0),
                "block" => (a["blocked"], a["sessions"]) = (json!(true), json!(0)),
                "unblock" => a["blocked"] = json!(false),
                _ => {}
            }
        }
        if act == "delete" && ok {
            accounts.retain(|a| a["id"] != id);
        }
        if let Some(f) = &mut self.found {
            (f["players"], f["accounts"]) = (Value::Array(players), Value::Array(accounts));
        }
        let kind = v["kind"].as_str().unwrap_or("");
        let words = match act {
            _ if !kind.is_empty() => stats_problem(kind),
            _ if !ok => "That didn't work.",
            "refresh" => "Up to date.",
            "remove" => "Off the list.",
            "hide" => "Hidden from Padloom. It can take a minute to count everywhere.",
            "allow" => "Back on the list.",
            "leave" => "Signed out everywhere.",
            "block" => "Blocked.",
            "unblock" => "Unblocked.",
            _ => "Deleted.",
        };
        (id.to_string(), words.to_string(), !ok || !kind.is_empty())
    }

    /// Who says that a profile somebody else has claimed is theirs. A claim can be taken away
    /// here, but not given: whoever it belongs to has to prove that like everybody else.
    fn disputed(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section_title(ui, "Claimed profiles");
        note(ui, "Somebody says one of these is theirs. Taking a claim away lets the real owner claim it; nobody is given one from here.", muted());
        if let Some((words, bad)) = &self.ruled {
            note(ui, words.as_str(), if *bad { gold() } else { win() });
        }
        let mut chosen = None;
        for d in self.disputes.clone() {
            let text = |v: &Value| v.as_str().unwrap_or("").to_string();
            let id = tracker::n(&d["id"]) as u64;
            let claim = &d["claim"];
            ui.add_space(8.0);
            hair_line(ui);
            let head = match claim["name"].as_str() {
                Some(name) => format!("{name}, claimed by {}", text(&claim["account"]["shown"])),
                None => "A profile nobody has claimed any more".to_string(),
            };
            ui.label(bold(plain(head)).size(14.0).color(ink()));
            note(ui, format!("{} ({}) wrote {}:", text(&d["account"]["shown"]), text(&d["account"]["name"]), super::execution_page::ago(tracker::n(&d["at"]) as u64)), muted());
            // Their own words, only ever shown as text.
            ui.add(egui::Label::new(plain(text(&d["note"])).size(13.0).color(ink())).wrap());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let free = self.ruling.is_none();
                if ui.add_enabled(free, ghost_button("Close this")).on_hover_text("Leaves the claim as it is").clicked() {
                    chosen = Some((id, json!({ "do": "close", "id": id })));
                }
                if claim.is_object() {
                    let sure = self.unsure == Some(id);
                    let button = egui::Button::new(plain(if sure { "Press again to take it away" } else { "Take the claim away" }).color(loss())).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, loss().gamma_multiply(0.6))).rounding(Rounding::same(8.0)).min_size(vec2(170.0, CTL_H));
                    if ui.add_enabled(free, button).clicked() {
                        if sure {
                            chosen = Some((id, json!({ "do": "release", "user": claim["user"], "claimed_at": claim["claimed_at"] })));
                        }
                        self.unsure = (!sure).then_some(id);
                    }
                }
                if self.ruling.as_ref().is_some_and(|r| r.0 == id) {
                    ui.spinner();
                }
            });
        }
        if let Some((id, ask)) = chosen {
            (self.ruled, self.unsure) = (None, None);
            self.ruling = Some((id, Job::new(ctx, "/api/admin/claims".into(), Some(ask))));
        }
    }

    /// The options of the row that is open. Says which was pressed.
    fn options(&mut self, ui: &mut egui::Ui, id: &str, all: Vec<Choice>) -> Option<&'static str> {
        let mut pressed = None;
        egui::Frame::none().inner_margin(egui::Margin { left: 66.0, right: 10.0, top: 6.0, bottom: 10.0 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let busy = self.doing.as_ref().map(|(_, act, _)| *act);
            for c in all {
                setting_row(ui, c.label, c.hint, |ui| {
                    let danger = matches!(c.act, "hide" | "block" | "delete");
                    let sure = c.act == "delete" && self.sure.as_deref() == Some(id);
                    let text = if sure { "Press again to delete" } else { c.label };
                    let button = if danger { egui::Button::new(plain(text).color(loss())).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, loss().gamma_multiply(0.6))).rounding(Rounding::same(8.0)).min_size(vec2(170.0, CTL_H)) } else { ghost_button(text).min_size(vec2(170.0, CTL_H)) };
                    if ui.add_enabled(busy.is_none(), button).clicked() {
                        if c.act == "delete" && !sure {
                            self.sure = Some(id.to_string());
                        } else {
                            self.sure = None;
                            pressed = Some(c.act);
                        }
                    }
                    if busy == Some(c.act) && self.doing.as_ref().is_some_and(|(who, _, _)| who == id) {
                        ui.spinner();
                    }
                });
            }
            if let Some((_, words, bad)) = self.said.as_ref().filter(|(who, _, _)| who == id) {
                note(ui, words.as_str(), if *bad { gold() } else { win() });
            }
        });
        pressed
    }
}

fn figure(ui: &mut egui::Ui, name: &str, value: Option<f64>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(plain(value.map_or("\u{2013}".into(), num)).size(26.0).family(figures()).color(ink()));
        ui.add(egui::Label::new(plain(name).size(12.0).color(muted())).wrap());
    });
}

impl App {
    /// The box on the Settings page to sign in and out.
    pub(super) fn account_card(&mut self, ui: &mut egui::Ui) {
        let look = account::look();
        account::freshen(ui.ctx());
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Account");
            match &look.account {
                Some(a) => self.signed_in(ui, a),
                None if look.waiting => {
                    setting_row(ui, "Finish in your browser", "Padloom opened Discord's page there. This changes by itself once you are done", |ui| {
                        if ui.add(ghost_button("Cancel")).clicked() {
                            account::cancel();
                        }
                        ui.spinner();
                    });
                }
                None => {
                    setting_row(ui, "Sign in", "Optional: everything in Padloom works without an account. Discord tells Padloom your name, picture and Discord ID, and nothing else", |ui| {
                        if ui.add(primary_button("Sign in with Discord")).clicked() {
                            account::sign_in(ui.ctx());
                        }
                    });
                }
            }
            if let Some(why) = &look.problem {
                ui.label(rt(why.as_str()).size(12.0).color(gold()));
            }
        });
    }

    fn signed_in(&mut self, ui: &mut egui::Ui, a: &Account) {
        let id = egui::Id::new("delete-account");
        let sure = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            face(ui, r, &a.id, &a.avatar, &a.shown);
            ui.add_space(4.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(ghost_button("Sign out")).clicked() {
                    account::sign_out();
                    ui.data_mut(|d| d.remove::<bool>(id));
                }
                if ui.add(ghost_button(if sure { "Press again to delete" } else { "Delete account" })).clicked() {
                    if sure {
                        account::delete(ui.ctx());
                    }
                    ui.data_mut(|d| d.insert_temp(id, !sure));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let (shown, under) = if super::veil::hides(|h| h.discord) { (ts("Your Discord account"), ts("Signed in with Discord")) } else { (a.shown.clone(), tf!("Signed in with Discord as {}", a.name)) };
                    two_lines(ui, bold(plain(shown)).size(15.0).color(ink()), plain(under).size(12.0).color(muted()));
                });
            });
        });
    }

    pub(super) fn admin_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        // Signed out, or not an admin any more: the tab goes, and this with it.
        if !account::is_admin() {
            self.page = Page::Settings;
            self.admin = Ui::default();
            return;
        }
        self.admin_pose();
        self.admin.hear(ctx);
        let mut open_profile = None;
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            self.header(ui, "Admin", cfg);
            note(ui, "Only your account has this tab.", muted());
            ui.add_space(8.0);
            page_scroll(ui, |ui| {
                dress(ui);
                let counts = self.admin.counts.clone().unwrap_or_default();
                let today = &counts["players"]["days"][0];
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.columns(4, |c| {
                        let of = |v: &Value| (!counts.is_null()).then(|| tracker::n(v));
                        figure(&mut c[0], "Players the site knows", of(&counts["players"]["players"]));
                        figure(&mut c[1], "Searches it answered today", of(&today["here"]));
                        figure(&mut c[2], "Searches stats.cc answered today", of(&today["asked"]));
                        figure(&mut c[3], "Padloom accounts", of(&counts["accounts"]));
                    });
                    ui.add_space(8.0);
                    let t = &mut self.admin;
                    setting_row(ui, "Add players", "The next hundred or so from the ranked leaderboards that the site doesn't know yet. Usually one look-up, five at most", |ui| {
                        if ui.add_enabled(t.gathering.is_none(), primary_button("Add 100 new players")).clicked() {
                            let platform = if t.console { "console" } else { "pc" };
                            t.gathering = Some(Job::new(ctx, "/api/admin/gather".into(), Some(json!({ "platform": platform }))));
                            t.gathered = None;
                        }
                        segmented(ui, &mut t.console, &[(true, "Console"), (false, "PC")]);
                        if t.gathering.is_some() {
                            ui.spinner();
                        }
                    });
                    if let Some((words, bad)) = &t.gathered {
                        note(ui, words.as_str(), if *bad { gold() } else { win() });
                    }
                });
                ui.add_space(12.0);
                if self.admin.ubisoft.about.is_object() {
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.admin.ubisoft.show(ui, ctx);
                    });
                    ui.add_space(12.0);
                }
                if !self.admin.disputes.is_empty() || self.admin.ruled.is_some() {
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.admin.disputed(ui, ctx);
                    });
                    ui.add_space(12.0);
                }
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Find someone");
                    ui.add_space(2.0);
                    let mut go = false;
                    ui.horizontal(|ui| {
                        let all: Vec<(usize, &str)> = PLATFORMS.iter().enumerate().map(|(i, p)| (i, p.1)).collect();
                        // The same name on the other platform, when one was just looked for.
                        go |= segmented(ui, &mut self.admin.platform, &all) && self.admin.asked.is_some();
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            go |= ui.add_enabled(!self.admin.query.trim().is_empty() && self.admin.searching.is_none(), primary_button("Search")).clicked();
                            let typed = ui.add(egui::TextEdit::singleline(&mut self.admin.query).hint_text(plain("Siege name, or the name or ID of a Padloom account").color(faint())).desired_width(ui.available_width()).margin(egui::Margin::symmetric(10.0, 7.0)).char_limit(32));
                            if typed.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                                go = true;
                                typed.request_focus();
                            }
                        });
                    });
                    if go {
                        self.admin.search(ctx);
                    }
                    ui.add_space(4.0);
                    if self.admin.searching.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            note(ui, "Searching", muted());
                        });
                    } else if let Some(why) = &self.admin.problem {
                        note(ui, why.as_str(), gold());
                    } else {
                        open_profile = self.admin_found(ui, ctx);
                    }
                });
                ui.add_space(12.0);
            });
        });
        if let Some(p) = open_profile {
            tracker::forget(&p);
            self.tracker.show(cfg, p);
            self.page = Page::Tracker;
            self.page_changed = Some(Instant::now());
        }
    }

    /// Who was found, with what can be done about whoever is opened. Gives back a player whose profile to show.
    fn admin_found(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Option<Player> {
        let t = &mut self.admin;
        let (Some(found), Some((platform, name))) = (t.found.clone(), t.asked.clone()) else {
            note(ui, "At least 3 letters find Siege players. If the site doesn't know the exact name, searching asks stats.cc, which is one look-up.", muted());
            return None;
        };
        let me = account::look().account.map(|a| a.id).unwrap_or_default();
        let ago = |v: &Value| super::execution_page::ago(tracker::n(v) as u64);
        let title = |ui: &mut egui::Ui, text: &str| {
            ui.add_space(8.0);
            ui.label(plain(text).size(13.0).family(semibold()).color(muted()));
            let r = ui.cursor();
            ui.painter().hline(r.left()..=r.left() + ui.available_width(), r.top(), Stroke::new(1.0_f32, line()));
            ui.add_space(4.0);
        };
        let mut chosen: Option<(String, &'static str, &'static str)> = None;
        let mut show = None;

        title(ui, "Siege players");
        let players = found["players"].as_array().cloned().unwrap_or_default();
        if let Some(kind) = found["problem"].as_str() {
            note(ui, stats_problem(kind), gold());
        }
        if players.is_empty() {
            let few = name.chars().count() < 3;
            note(ui, if few { "Type at least 3 letters to find Siege players.".to_string() } else { format!("No player whose name starts with \u{201C}{name}\u{201D} on {}.", PLATFORMS[platform.min(2)].1) }, muted());
        }
        for v in &players {
            let Some(p) = tracker::player_of(v) else { continue };
            let state = v["state"].as_str().unwrap_or("listed");
            let open = t.open.as_deref() == Some(p.id.as_str());
            let said = match state {
                "listed" => ("On the list", win()),
                "out" => ("Off the list", gold()),
                _ => ("Hidden", loss()),
            };
            let under = format!("{}, checked {}", PLATFORMS.iter().find(|(slug, _)| *slug == p.platform).map_or(p.platform.as_str(), |(_, n)| n), ago(&v["seen"]));
            if row(ui, open, |ui, r| portrait(ui, r, &p, None), &p.username, &under, said) {
                t.open = (!open).then(|| p.id.clone());
                t.sure = None;
            }
            if open {
                match t.options(ui, &p.id, for_player(state)) {
                    Some("open") => show = Some(p),
                    Some(act) => chosen = Some((p.id, act, "/api/admin/player")),
                    None => {}
                }
            }
        }

        title(ui, "Padloom accounts");
        let accounts = found["accounts"].as_array().cloned().unwrap_or_default();
        if accounts.is_empty() {
            note(ui, format!("Nobody signed in to Padloom has \u{201C}{name}\u{201D} in their name."), muted());
        }
        for v in &accounts {
            let text = |k: &str| v[k].as_str().unwrap_or("");
            let (id, blocked, sessions) = (text("id"), v["blocked"].as_bool() == Some(true), tracker::n(&v["sessions"]) as u64);
            let open = t.open.as_deref() == Some(id);
            let said = match () {
                _ if id == me => ("You", pal().accent),
                _ if blocked => ("Blocked", loss()),
                _ if v["admin"].as_bool() == Some(true) => ("Admin", pal().accent),
                _ if sessions > 0 => ("Signed in", win()),
                _ => ("Signed out", muted()),
            };
            let under = format!("{}, last here {}", text("name"), ago(&v["seen"]));
            if row(ui, open, |ui, r| face(ui, r, id, text("avatar"), text("shown")), text("shown"), &under, said) {
                t.open = (!open).then(|| id.to_string());
                t.sure = None;
            }
            if open && id == me {
                egui::Frame::none().inner_margin(egui::Margin { left: 66.0, right: 10.0, top: 4.0, bottom: 8.0 }).show(ui, |ui| note(ui, "This is you. Sign out or delete your account on the Settings page.", muted()));
            } else if open {
                if let Some(act) = t.options(ui, id, for_account(blocked, sessions)) {
                    chosen = Some((id.to_string(), act, "/api/admin/account"));
                }
            }
        }
        if let Some((id, act, path)) = chosen {
            t.said = None;
            let job = Job::new(ctx, path.into(), Some(json!({ "id": id, "do": act })));
            t.doing = Some((id, act, job));
        }
        show
    }

    /// Dev aid: with PADLOOM_SNAPSHOT_ADMIN naming a file, its answer is shown as if it had been searched for.
    fn admin_pose(&mut self) {
        if self.snapshot.is_none() || self.admin.found.is_some() {
            return;
        }
        let Some(v) = std::env::var_os("PADLOOM_SNAPSHOT_ADMIN").and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
        let t = &mut self.admin;
        t.query = v["name"].as_str().unwrap_or("").to_string();
        (t.asked, t.open) = (Some((0, t.query.clone())), v["open"].as_str().map(str::to_string));
        (t.counts, t.counted, t.found) = (Some(v["counts"].clone()), Some(Instant::now()), Some(v["found"].clone()));
        t.disputes = v["disputes"].as_array().cloned().unwrap_or_default();
        (t.ubisoft.about, t.ubisoft.ticket) = (v["ubisoft"].clone(), v["ubisoft_code"].as_str().map(String::from));
        t.gathered = v["gathered"].is_object().then(|| gathered(&v["gathered"]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found() -> Ui {
        Ui { found: Some(json!({ "players": [{ "id": "p", "username": "Nordwind", "state": "listed", "level": 5 }], "accounts": [{ "id": "a", "blocked": false, "sessions": 2 }] })), ..Default::default() }
    }

    #[test]
    fn adding_players_says_what_came_of_it() {
        let said = |v: Value| gathered(&v);
        assert_eq!(said(json!({ "added": 100, "asks": 1 })), ("Added 100 new players. It took 1 look-up.".into(), false));
        assert_eq!(said(json!({ "added": 1, "asks": 5 })), ("Added 1 new player. It took 5 look-ups.".into(), false));
        let (words, bad) = said(json!({ "added": 0, "asks": 5 }));
        assert!(bad && words.starts_with("Nobody new this time.") && words.contains("Press again"));
        let (words, bad) = said(json!({ "added": 40, "asks": 2, "full": true }));
        assert!(!bad && words.starts_with("Added 40") && words.contains("tomorrow"));
        assert!(said(json!({ "added": 0, "asks": 1, "problem": "quota_exceeded" })).0.contains(stats_problem("quota_exceeded")));
    }

    #[test]
    fn signing_in_to_ubisoft_goes_on_from_what_was_said() {
        let mut u = Ubisoft { email: "me@example.test".into(), about: json!({ "on": false }), ..Default::default() };
        let on = |u: &Ubisoft| u.about["on"].as_bool() == Some(true);
        u.hear(Ok(json!({ "code": "two" })));
        assert!(u.ticket.as_deref() == Some("two") && !on(&u));
        // A code that wasn't right can be typed again.
        u.hear(Err("wrong".into()));
        assert!(u.ticket.is_some() && u.said.as_ref().unwrap().1);
        u.hear(Ok(json!({ "ok": false, "problem": "friends" })));
        assert!(u.ticket.is_none() && !on(&u) && u.said.as_ref().unwrap().0.contains("friend requests"));
        u.hear(Ok(json!({ "ok": true, "on": true, "name": "Padloom-Claims", "problem": null, "saved": true, "unsaved": null })));
        assert!(on(&u) && u.said.is_none() && u.about["name"] == "Padloom-Claims" && u.password.is_empty());
        // Signed in all the same when only saving the login didn't work.
        for why in ["code", "blocked", "refused", "unreachable"] {
            u.hear(Ok(json!({ "ok": true, "on": true, "name": "Padloom-Claims", "problem": null, "saved": false, "unsaved": why })));
            assert!(on(&u) && u.said.as_ref().unwrap().0.contains("wasn't saved"));
        }
        u.hear(Ok(json!({ "ok": true })));
        assert!(!on(&u));
    }

    #[test]
    fn what_was_done_shows_in_the_list() {
        let mut t = found();
        let state = |t: &Ui| t.found.as_ref().unwrap()["players"][0]["state"].as_str().unwrap().to_string();
        assert!(!t.settle("p", "remove", &json!({ "ok": true })).2 && state(&t) == "out");
        assert!(!t.settle("p", "hide", &json!({ "ok": true })).2 && state(&t) == "hidden");
        t.settle("p", "allow", &json!({ "ok": true, "player": { "id": "p", "username": "Suedwind", "state": "listed", "level": 6 } }));
        assert!(state(&t) == "listed" && t.found.as_ref().unwrap()["players"][0]["username"] == "Suedwind");
        // What didn't work changes nothing, and says so.
        let said = t.settle("p", "remove", &json!({ "ok": false }));
        assert!(said.2 && state(&t) == "listed");
        assert!(t.settle("p", "refresh", &json!({ "ok": false, "kind": "unknown_profile" })).1.contains("doesn't know"));

        t.settle("a", "block", &json!({ "ok": true }));
        let a = t.found.as_ref().unwrap()["accounts"][0].clone();
        assert!(a["blocked"] == true && a["sessions"] == 0);
        t.settle("a", "delete", &json!({ "ok": false }));
        assert_eq!(t.found.as_ref().unwrap()["accounts"].as_array().unwrap().len(), 1);
        t.settle("a", "delete", &json!({ "ok": true }));
        assert!(t.found.as_ref().unwrap()["accounts"].as_array().unwrap().is_empty());
    }

    #[test]
    fn the_options_fit_where_someone_stands() {
        let acts = |all: Vec<Choice>| all.iter().map(|c| c.act).collect::<Vec<_>>();
        assert_eq!(acts(for_player("listed")), ["open", "refresh", "remove", "hide"]);
        assert_eq!(acts(for_player("out")), ["open", "allow", "hide"]);
        assert_eq!(acts(for_player("hidden")), ["allow"]);
        assert_eq!(acts(for_account(false, 1)), ["leave", "block", "delete"]);
        assert_eq!(acts(for_account(true, 0)), ["unblock", "delete"]);
    }
}
