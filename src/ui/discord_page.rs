//! The Discord page: what shows under your name on Discord, a picture of how it will look, and
//! the keys that mute and deafen Discord from a controller button.

use super::theme::*;
use super::App;
use crate::discord::{self, Activity, Link, Vars};
use crate::engine::Status;
use crate::model::{ActivityKind, Config, PresenceMode};
use eframe::egui::{self, RichText, Rounding, Stroke, vec2};

/// A line to type into, with its name and a hint under it.
fn field(ui: &mut egui::Ui, name: &str, about: &str, text: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(190.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(name).color(pal().text));
            if !about.is_empty() {
                ui.label(RichText::new(about).size(11.5).color(pal().faint));
            }
        });
        ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY));
    });
    ui.add_space(4.0);
}

/// Time to get to Discord and click "Record Keybind" before the key is pressed.
const SEND_AFTER: std::time::Duration = std::time::Duration::from_secs(3);

/// Presses the keys together and lets go of them after `SEND_AFTER`, off the UI thread.
fn send_soon(what: crate::model::DiscordKey) {
    let _ = std::thread::Builder::new().name("padloom-discord-key".into()).spawn(move || {
        std::thread::sleep(SEND_AFTER);
        crate::output::play_def(&crate::model::MacroDef { name: String::new(), steps: what.steps(), repeat: 1, hotkey: None });
    });
}

/// How the live score stands for each game, under its switch.
fn live_score_notes(ui: &mut egui::Ui) {
    use crate::livescore::{Game, Setup};
    let (games, listen_error) = crate::livescore::setup();
    let mut lines: Vec<(String, bool)> = games
        .iter()
        .map(|(g, s)| match (g, s) {
            (Game::Dota2, Setup::Ready) => (format!("{}: set up. In Steam, add -gamestateintegration to its launch options, then start it again.", g.name()), false),
            (_, Setup::Ready) => (format!("{}: set up. Start the game again for it to begin.", g.name()), false),
            (_, Setup::NotInstalled) => (format!("{}: not installed.", g.name()), false),
            (_, Setup::Failed(why)) => (format!("{}: {why}", g.name()), true),
        })
        .collect();
    lines.push(("League of Legends: nothing to set up; it works during a match.".to_string(), false));
    if let Some(e) = listen_error {
        lines.push((format!("Padloom {e}, so Counter-Strike 2 and Dota 2 can't reach it."), true));
    }
    if let Some(s) = crate::livescore::current() {
        lines.push((format!("Score from the game now: {} to {}", s[0], s[1]), false));
    }
    for (text, bad) in lines {
        ui.add(egui::Label::new(RichText::new(text).size(11.5).color(if bad { pal().face_y } else { pal().faint })).wrap());
    }
}

/// A key to press, with its name.
fn key_row(ui: &mut egui::Ui, name: &str, about: &str, slot: &mut Option<crate::scripts::Hotkey>, id: &str) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(name).color(pal().text));
            ui.label(RichText::new(about).size(11.5).color(pal().faint));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| App::hotkey_chip(ui, egui::Id::new(("discord-key", id)), slot));
    });
}

/// How the status will look on Discord, near enough: the title, the picture, the lines, the
/// clock and the buttons.
fn preview(ui: &mut egui::Ui, title: &str, act: Option<&Activity>, why_not: &str) {
    let width = ui.available_width().min(340.0);
    let Some(a) = act else {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 96.0), egui::Sense::hover());
        ui.painter().rect(rect, Rounding::same(10.0), pal().inset, Stroke::new(1.0_f32, pal().border));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, why_not, egui::FontId::proportional(12.5), pal().muted);
        return;
    };
    let buttons = a.buttons.len() as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 118.0 + buttons * 36.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect(rect, Rounding::same(10.0), pal().inset, Stroke::new(1.0_f32, pal().border));
    let x = rect.left() + 14.0;
    p.text(egui::pos2(x, rect.top() + 18.0), egui::Align2::LEFT_CENTER, format!("{} {title}", a.kind.label()), egui::FontId::new(11.5, semibold()), pal().muted);
    // The picture: Padloom can't fetch it, so its place is marked.
    let tile = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 34.0), vec2(64.0, 64.0));
    let mut text_x = x;
    if a.large_image.is_some() {
        p.rect_filled(tile, Rounding::same(8.0), pal().card_hi);
        p.text(tile.center(), egui::Align2::CENTER_CENTER, "picture", egui::FontId::proportional(10.5), pal().faint);
        if a.small_image.is_some() {
            let c = tile.right_bottom() - vec2(4.0, 4.0);
            p.circle_filled(c, 12.0, pal().inset);
            p.circle_filled(c, 9.5, pal().accent_dim);
        }
        text_x = tile.right() + 12.0;
    }
    let clip = p.with_clip_rect(egui::Rect::from_min_max(egui::pos2(text_x, rect.top()), egui::pos2(rect.right() - 12.0, rect.bottom())));
    let mut y = tile.top() + 9.0;
    clip.text(egui::pos2(text_x, y), egui::Align2::LEFT_CENTER, title, egui::FontId::new(14.0, semibold()), pal().text);
    for line in [&a.details, &a.state].into_iter().flatten() {
        y += 18.0;
        clip.text(egui::pos2(text_x, y), egui::Align2::LEFT_CENTER, line, egui::FontId::proportional(12.5), pal().text.gamma_multiply(0.85));
    }
    if let Some(start) = a.start {
        y += 18.0;
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()).saturating_sub(start);
        clip.text(egui::pos2(text_x, y), egui::Align2::LEFT_CENTER, format!("{}:{:02}", secs / 60, secs % 60), egui::FontId::new(12.0, semibold()), pal().teal);
    }
    for (i, (label, _)) in a.buttons.iter().enumerate() {
        let b = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 110.0 + i as f32 * 36.0), vec2(width - 28.0, 30.0));
        p.rect_filled(b, Rounding::same(6.0), pal().card_hi);
        p.text(b.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::new(12.5, semibold()), pal().text);
    }
}

impl App {
    /// Muting and deafening Discord from a controller button. Discord takes no orders from other
    /// programs for this, but it listens for keys of the user's choosing: Padloom presses one.
    fn discord_keys_card(&mut self, ui: &mut egui::Ui) {
        use crate::model::{Action, Binding, Btn, DiscordKey};
        let button = self.kind.label(Btn::Misc1);
        let set = self.edit_set;
        let on_button = |edit: &crate::model::Profile, what: DiscordKey| edit.sets[set].buttons.iter().find(|(_, b)| b.actions == [Action::Discord { what }]).map(|(b, _)| *b);
        let mut bind_mute = false;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Mute and deafen from your controller");
            ui.add(egui::Label::new(RichText::new("Padloom presses Discord's own shortcuts: Ctrl+Shift+M for mute and Ctrl+Shift+D for deafen. They work as they are while Discord is the window in front. To use them inside a game, teach Discord each one once: click Send in 3 seconds here, then in Discord open Settings → Keybinds → Add a Keybind, choose Toggle Mute (or Toggle Deafen), click Record Keybind and wait for the keys to arrive.").size(12.0).color(pal().muted)).wrap());
            ui.add_space(8.0);
            for (name, key, vk) in [("Toggle mute", "Ctrl+Shift+M", DiscordKey::Mute), ("Toggle deafen", "Ctrl+Shift+D", DiscordKey::Deafen)] {
                let id = egui::Id::new(("discord-send", key));
                let sent: Option<std::time::Instant> = ui.data(|d| d.get_temp(id));
                let left = sent.map(|t| SEND_AFTER.saturating_sub(t.elapsed())).filter(|l| !l.is_zero());
                let bound = on_button(&self.edit, vk);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(format!("{name} · {key}")).color(pal().text));
                        let about = match bound {
                            Some(b) => format!("On {} in set {} of {}", self.kind.label(b), set + 1, self.edit.name),
                            None if vk == DiscordKey::Mute => "Not on a button yet".to_string(),
                            None => "On any button: Add action, then Discord, in the Controller tab".to_string(),
                        };
                        ui.label(RichText::new(about).size(11.5).color(pal().faint));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match left {
                            Some(l) => {
                                ui.label(RichText::new(format!("Pressing {key} in {}…", l.as_secs() + 1)).color(pal().teal));
                                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                            }
                            None => {
                                if ui.add(ghost_button("Send in 3 seconds")).on_hover_text(format!("Presses {key} once, three seconds from now")).clicked() {
                                    send_soon(vk);
                                    ui.data_mut(|d| d.insert_temp(id, std::time::Instant::now()));
                                }
                            }
                        }
                        if vk == DiscordKey::Mute && bound != Some(Btn::Misc1) {
                            let taken = self.edit.sets[set].buttons.get(&Btn::Misc1).is_some_and(|b| !b.is_empty());
                            let text = if taken { format!("Replace what the {button} button does") } else { format!("Put it on the {button} button") };
                            if ui.add(primary_button(&text)).on_hover_text(format!("In set {} of {}", set + 1, self.edit.name)).clicked() {
                                bind_mute = true;
                            }
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
        if bind_mute && self.snapshot.is_none() {
            self.edit.sets[set].buttons.insert(Btn::Misc1, Binding { actions: vec![Action::Discord { what: DiscordKey::Mute }], ..Default::default() });
            self.commit_profile();
            self.notify(format!("The {button} button now mutes Discord"), false);
        }
    }

    /// Keeps Discord told of what to show. Runs every frame; the connection does the waiting.
    pub(super) fn discord_tick(&mut self, cfg: &Config, status: &Status) {
        if self.snapshot.is_some() {
            return;
        }
        let game = if cfg.discord.enabled { crate::platform::running_game() } else { None };
        // The game's own score, where it gives one, comes before the one kept by hand.
        crate::livescore::sync(cfg.discord.enabled && cfg.discord.live_score, game.as_deref());
        let score = crate::livescore::current().unwrap_or_else(discord::score);
        discord::set(discord::activity(&cfg.discord, &Vars { game: game.as_deref(), score, score_line: crate::livescore::current_line(), profile: &status.effective_profile }));
    }

    pub(super) fn discord_page(&mut self, ctx: &egui::Context, cfg: &mut Config, status: &Status) {
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Discord", cfg);
            ui.label(RichText::new("What shows under your name on Discord while Padloom runs: the game you are playing and its score, or a status you make yourself.").size(12.0).color(pal().muted));
            ui.add_space(8.0);
            // Dev aid: a snapshot shows made-up settings (PADLOOM_SNAPSHOT_DISCORD=own for a status
            // of one's own), never the real ones.
            let mut demo = crate::model::DiscordCfg { enabled: true, app_id: "1234567890123456789".into(), link_button: true, ..Default::default() };
            if std::env::var("PADLOOM_SNAPSHOT_DISCORD").is_ok_and(|v| v == "own") {
                demo.mode = PresenceMode::Custom;
                demo.custom = crate::model::CustomPresence { kind: ActivityKind::Competing, details: "Ranked in {game}".into(), state: "Score {score}".into(), large_image: "https://example.com/me.png".into(), large_text: "Diamond II".into(), small_image: "https://example.com/rank.png".into(), buttons: [crate::model::PresenceButton { label: "Watch me live".into(), url: "https://twitch.tv/example".into() }, crate::model::PresenceButton { label: "My clips".into(), url: "https://youtube.com/@example".into() }], ..Default::default() };
            }
            let d = if self.snapshot.is_some() { &mut demo } else { &mut cfg.discord };
            let game = if self.snapshot.is_some() { Some("Rocket League".to_string()) } else { crate::platform::running_game() };
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    toggle_row(ui, "Show on Discord", "Needs the Discord app running on this PC. Off shows nothing.", &mut d.enabled);
                    if d.enabled {
                        let (text, col) = match (discord::app_id(d), discord::link()) {
                            (None, _) => ("Needs an Application ID (below) before anything can show.".to_string(), pal().danger),
                            (_, Link::Connected(name)) => (format!("Connected to Discord as {name}."), pal().teal),
                            (_, Link::NoDiscord) => ("Waiting for Discord: open the Discord app on this PC.".to_string(), pal().muted),
                            (_, Link::Refused(why)) => (format!("Discord said no: {why}"), pal().danger),
                            (_, Link::Off) => ("Nothing to show right now.".to_string(), pal().muted),
                        };
                        ui.label(RichText::new(text).size(12.0).color(col));
                    }
                });
                ui.add_space(12.0);
                self.discord_keys_card(ui);
                if !d.enabled {
                    return;
                }
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        section_title(ui, "What to show");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            segmented(ui, &mut d.mode, &[(PresenceMode::Custom, "My own status"), (PresenceMode::Game, "My game, with Padloom")]);
                        });
                    });
                    ui.add_space(8.0);
                    let needs_id = d.mode == PresenceMode::Custom || discord::PADLOOM_APP_ID.is_empty();
                    if needs_id {
                        field(ui, "Application ID", "From your Discord application", &mut d.app_id, "A long number, such as 1234567890123456789");
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("The title people see (\"Playing …\") is the name of a Discord application. Make one, name it what the title should say, and paste its Application ID here.").size(12.0).color(pal().muted));
                            if ui.add(ghost_button("Open Discord's developer page")).clicked() {
                                crate::platform::open_url(discord::PORTAL);
                            }
                        });
                        ui.add_space(8.0);
                    }
                    match d.mode {
                        PresenceMode::Game => {
                            toggle_row(ui, "Only while a game is running", "Off = shows \"Not in a game\" the rest of the time", &mut d.only_in_game);
                            toggle_row(ui, "Show how long you have played", "A clock that starts when the game does", &mut d.show_time);
                            toggle_row(ui, "Add a \"Download Padloom\" button", "Takes people to Padloom's latest release", &mut d.link_button);
                            toggle_row(ui, "Show the score", "Most games don't give out their score, so you keep it: with the keys below, or here", &mut d.show_score);
                            if d.show_score {
                                toggle_row(ui, "Take the score from the game", "Counter-Strike 2, Dota 2 and League of Legends give Padloom the score themselves. Every other game uses the score you keep", &mut d.live_score);
                                if d.live_score {
                                    live_score_notes(ui);
                                }
                                ui.add_space(6.0);
                                for (name, about, colour) in [("Your team's colour", "For games with coloured teams: a square of it shows beside your score", &mut d.my_colour), ("Their team's colour", "The same, beside their score", &mut d.their_colour)] {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 1.0;
                                            ui.label(RichText::new(name).color(pal().text));
                                            ui.label(RichText::new(about).size(11.5).color(pal().faint));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            segmented(ui, colour, &crate::model::TeamColour::ALL);
                                        });
                                    });
                                    ui.add_space(4.0);
                                }
                                let score = discord::score();
                                ui.horizontal(|ui| {
                                    for (side, name) in [(0usize, "You"), (1, "Them")] {
                                        ui.label(RichText::new(name).color(pal().muted));
                                        if ui.add(ghost_button("−")).clicked() {
                                            discord::bump(side, -1);
                                        }
                                        ui.label(RichText::new(score[side].to_string()).size(18.0).family(semibold()));
                                        if ui.add(ghost_button("+")).clicked() {
                                            discord::bump(side, 1);
                                        }
                                        ui.add_space(14.0);
                                    }
                                    if ui.add(ghost_button("Reset")).clicked() {
                                        discord::reset_score();
                                    }
                                });
                                ui.add_space(6.0);
                                key_row(ui, "You scored", "A key that adds one to your side", &mut d.mine_key, "mine");
                                key_row(ui, "They scored", "A key that adds one to their side", &mut d.theirs_key, "theirs");
                                key_row(ui, "New match", "A key that sets both back to nothing", &mut d.reset_key, "reset");
                            }
                        }
                        PresenceMode::Custom => {
                            let c = &mut d.custom;
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Kind of status").color(pal().text));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    segmented(ui, &mut c.kind, &[(ActivityKind::Competing, "Competing in"), (ActivityKind::Watching, "Watching"), (ActivityKind::Listening, "Listening to"), (ActivityKind::Playing, "Playing")]);
                                });
                            });
                            ui.add_space(6.0);
                            field(ui, "First line", "At least two letters", &mut c.details, "Ranked in {game}");
                            field(ui, "Second line", "At least two letters", &mut c.state, "Score {score}");
                            ui.label(RichText::new("In any line: {game} is the game running, {score} the score you keep under \"My game\" (\"3 – 1\"), {mine} and {theirs} its two sides, {profile} your Padloom profile.").size(11.5).color(pal().faint));
                            ui.add_space(8.0);
                            section_title(ui, "Pictures");
                            field(ui, "Large picture", "A link to a picture", &mut c.large_image, "https://… ending in .png, .jpg or .gif");
                            field(ui, "Its hover text", "", &mut c.large_text, "Shown when the picture is pointed at");
                            field(ui, "Small picture", "On the large one's corner", &mut c.small_image, "https://…");
                            field(ui, "Its hover text", "", &mut c.small_text, "Shown when the small picture is pointed at");
                            ui.label(RichText::new("Discord fetches pictures itself, so a picture has to be on the internet: paste its link. A picture uploaded to your Discord application (Rich Presence → Art assets) works by its name instead.").size(11.5).color(pal().faint));
                            ui.add_space(8.0);
                            toggle_row(ui, "Show a clock", "Counts up from when the status went up", &mut c.show_time);
                            ui.add_space(8.0);
                            section_title(ui, "Buttons");
                            for (i, b) in c.buttons.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("Button {}", i + 1)).color(pal().text));
                                    ui.add(egui::TextEdit::singleline(&mut b.label).hint_text("What it says").desired_width(170.0).char_limit(32));
                                    ui.add(egui::TextEdit::singleline(&mut b.url).hint_text("https://… where it goes").desired_width(f32::INFINITY));
                                });
                                if !b.url.trim().is_empty() && !discord::link_ok(&b.url) {
                                    ui.label(RichText::new("That link needs to start with https:// and have no spaces, or the button is left out.").size(11.5).color(pal().danger));
                                } else if !b.url.trim().is_empty() && b.label.trim().is_empty() {
                                    ui.label(RichText::new("Give the button something to say, or it is left out.").size(11.5).color(pal().danger));
                                }
                                ui.add_space(2.0);
                            }
                            ui.label(RichText::new("Other people see the buttons on your profile; Discord may not show you your own.").size(11.5).color(pal().faint));
                        }
                    }
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "How it will look");
                    ui.add_space(6.0);
                    let vars = Vars { game: game.as_deref(), score: crate::livescore::current().unwrap_or_else(discord::score), score_line: crate::livescore::current_line(), profile: &status.effective_profile };
                    let shown = discord::activity(d, &vars).map(|x| x.1);
                    let title = if d.mode == PresenceMode::Game && !discord::PADLOOM_APP_ID.is_empty() { "Padloom" } else { "your application's name" };
                    let why_not = if discord::app_id(d).is_none() { "Add an Application ID to see it" } else { "Nothing shows until a game is running" };
                    preview(ui, title, shown.as_ref(), why_not);
                    if shown.as_ref().is_some_and(|a| a.start.is_some()) {
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                    }
                });
            });
        });
    }
}
