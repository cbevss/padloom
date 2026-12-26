//! The Discord page: what shows under your name on Discord, a picture of how it will look, and
//! the keys that mute and deafen Discord from a controller button.

use super::theme::*;
use super::App;
use crate::discord::{self, Activity, Link, Vars};
use crate::engine::Status;
use crate::model::{ActivityKind, Config, DiscordCfg, PresenceMode, ScoreAreas, StatusCfg};
use eframe::egui::{self, Rounding, Stroke, vec2};
use std::time::{Duration, Instant};

/// The games of the "What to show" box: which one's settings are open, and what it goes by.
#[derive(Default)]
pub struct Games {
    /// The one chosen, by hand or by being opened. None is while no game is open. Nothing has
    /// chosen one yet while the outer one is None.
    chosen: Option<Option<String>>,
    /// The games open now, and when each was last seen to be.
    open: Vec<(String, Instant)>,
    /// The list, and when it was made.
    list: Option<(Instant, Vec<String>)>,
}

/// The game that pictures of the page show as the one running.
const SHOWN_GAME: &str = "Rocket League";

/// A game gone for less than this has not been closed and opened again: some start one program
/// from another, and one look at the PC's programs can miss one.
const STILL_OPEN: Duration = Duration::from_secs(15);

/// Notes the games open now, and gives those that have just been opened, by their place in `now`.
fn just_opened(open: &mut Vec<(String, Instant)>, now: &[(String, String)], at: Instant) -> Vec<usize> {
    let mut new = Vec::new();
    for (i, (name, _)) in now.iter().enumerate() {
        match open.iter_mut().find(|o| o.0 == *name) {
            Some(o) => o.1 = at,
            None => {
                open.push((name.clone(), at));
                new.push(i);
            }
        }
    }
    open.retain(|o| at.saturating_duration_since(o.1) < STILL_OPEN);
    new
}

impl Games {
    /// Goes to the settings of a game that has just been opened, and remembers it for the list.
    /// One that stays open changes nothing, so another can be chosen meanwhile.
    fn notice(&mut self, d: &mut DiscordCfg, now: &[(String, String)], at: Instant) {
        // The first of several is the one the status is about.
        for (name, path) in just_opened(&mut self.open, now, at).into_iter().rev().map(|i| &now[i]) {
            d.saw(name, crate::platform::game_from_path(path).as_deref(), path);
            self.chosen = Some(Some(name.clone()));
            self.list = None;
        }
    }
}

/// The games to choose from: those found on this PC, those opened before that are still there,
/// and any with something already set for them.
fn games_to_list(found: Vec<String>, d: &DiscordCfg, there: impl Fn(&str) -> bool) -> Vec<String> {
    let seen = d.seen.iter().filter(|s| there(&s.1)).map(|s| s.0.clone());
    let set = d.games.iter().map(|s| s.game.clone()).filter(|g| !g.is_empty());
    let drawn = d.score_areas.iter().filter(|a| a.any_set()).map(|a| a.game.clone());
    crate::games::sorted(found.into_iter().chain(seen).chain(set).chain(drawn).collect())
}

/// The dropdown that says whose settings these are, with a word beside it when that game is open.
fn game_menu(ui: &mut egui::Ui, list: &[String], open: &[String], chosen: &mut Option<String>) {
    const NO_GAME: &str = "While no game is open";
    let now = chosen.clone().unwrap_or_else(|| tr(NO_GAME).to_string());
    // Dev aid: a picture of the page with the list open.
    if std::env::var_os("PADLOOM_SNAPSHOT_LIST").is_some() {
        let id = ui.make_persistent_id(egui::Id::new("discord-game")).with("popup");
        ui.memory_mut(|m| m.open_popup(id));
    }
    egui::ComboBox::from_id_salt("discord-game").width(280.0).height(360.0).selected_text(egui::RichText::new(now).color(pal().text)).show_ui(ui, |ui| {
        ui.selectable_value(chosen, None, tx(NO_GAME));
        ui.separator();
        for g in list {
            let text = if open.contains(g) { tf!("{g} (open now)") } else { g.clone() };
            ui.selectable_value(chosen, Some(g.clone()), text);
        }
    });
    if chosen.as_ref().is_some_and(|g| open.contains(g)) {
        ui.label(rt("Open now").size(12.0).color(pal().teal));
    }
}

/// How a chosen game's status will look, with a made-up score where Padloom would have one.
fn example(d: &DiscordCfg, game: Option<&str>, profile: &str) -> Option<Activity> {
    let s = d.of(game);
    let feed = game.and_then(crate::livescore::Game::of).filter(|_| s.live_score);
    let siege = game.is_some_and(crate::replay::is_siege);
    let places = game.and_then(|g| ScoreAreas::for_game(&d.score_areas, g)).map(|a| a.places()).unwrap_or_default();
    let clock = feed.is_some_and(|f| f.has_clock()) || places.iter().any(|p| p.clock.is_set());
    let score = (feed.is_some() || siege || !places.is_empty()).then_some([3, 1]);
    let vars = Vars { game, score, score_line: feed.map(|f| crate::livescore::example(f, [3, 1])), clock: clock.then_some(crate::screenscore::Clock { secs: 252, overtime: false }), profile };
    discord::example(s, &vars).map(|x| x.1)
}

/// A line to type into, with its name and a hint under it.
fn field(ui: &mut egui::Ui, name: &str, about: &str, text: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(190.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(rt(name).color(pal().text));
            if !about.is_empty() {
                ui.label(rt(about).size(11.5).color(pal().faint));
            }
        });
        ui.add(egui::TextEdit::singleline(text).hint_text(tx(hint)).desired_width(f32::INFINITY));
    });
    ui.add_space(4.0);
}

/// Time to get to Discord and click "Record Keybind" before the key is pressed.
const SEND_AFTER: Duration = Duration::from_secs(3);

/// Presses the keys together and lets go of them after `SEND_AFTER`, off the UI thread.
fn send_soon(what: crate::model::DiscordKey) {
    let _ = std::thread::Builder::new().name("padloom-discord-key".into()).spawn(move || {
        std::thread::sleep(SEND_AFTER);
        crate::output::play_def(&crate::model::MacroDef { name: String::new(), steps: what.steps(), repeat: 1, hotkey: None });
    });
}

/// How a game's own score stands, under its switch. `open` is whether it is the game running.
fn live_score_notes(ui: &mut egui::Ui, game: crate::livescore::Game, open: bool) {
    use crate::livescore::{Game, Setup};
    let (games, listen_error) = crate::livescore::setup();
    let mut lines: Vec<(String, bool)> = games
        .iter()
        .filter(|(g, _)| *g == game)
        .map(|(g, s)| match (g, s) {
            (Game::Dota2, Setup::Ready) => (tf!("{}: set up. In Steam, add -gamestateintegration to its launch options, then start it again.", g.name()), false),
            (_, Setup::Ready) => (tf!("{}: set up. Start the game again for it to begin.", g.name()), false),
            (_, Setup::NotInstalled) => (tf!("{}: not installed.", g.name()), false),
            (_, Setup::Failed(why)) => (format!("{}: {why}", g.name()), true),
        })
        .collect();
    if game == Game::League {
        lines.push(("League of Legends: nothing to set up; it works during a match.".to_string(), false));
    }
    if let Some(e) = listen_error.filter(|_| matches!(game, Game::Cs2 | Game::Dota2)) {
        lines.push((tf!("Padloom {e}, so Counter-Strike 2 and Dota 2 can't reach it."), true));
    }
    if let Some(c) = crate::livescore::current_clock().filter(|_| open) {
        lines.push((tf!("Clock from the game now: {}", c.text()), false));
    }
    if let Some(s) = crate::livescore::current().filter(|_| open) {
        lines.push((tf!("Score from the game now: {} to {}", s[0], s[1]), false));
    }
    for (text, bad) in lines {
        ui.add(egui::Label::new(rt(text).size(11.5).color(if bad { pal().face_y } else { pal().faint })).wrap());
    }
}

/// What a game's status says: the time played, its score and its clock. `open` is whether it is
/// the game running.
fn game_rows(ui: &mut egui::Ui, s: &mut StatusCfg, areas: &mut Vec<ScoreAreas>, game: &str, open: bool, snapshot: bool) {
    toggle_row(ui, "Show how long you have played", "A clock that starts when the game does", &mut s.show_time);
    toggle_row(ui, "Show the score", "Under the game's name. Nothing shows until Padloom has a score", &mut s.show_score);
    if !s.show_score {
        return;
    }
    // A game that tells Padloom its score needs nothing read off the screen, so none of that shows.
    if let Some(feed) = crate::livescore::Game::of(game) {
        let about = if feed.has_clock() { tf!("{} gives Padloom its score and its clock itself: there is nothing to set up on the screen", feed.name()) } else { tf!("{} gives Padloom its score itself: there is nothing to set up on the screen", feed.name()) };
        toggle_row(ui, "Take the score from the game", &about, &mut s.live_score);
        if s.live_score {
            live_score_notes(ui, feed, open);
        }
        if feed.has_clock() {
            toggle_row(ui, "Show the game's clock", "The time on the game's own clock beside the score, and whether it is overtime", &mut s.show_game_clock);
        }
        return;
    }
    // Siege says how every round ended, so its score needs no picture either. Only its clock is
    // nowhere but on the screen.
    let siege = crate::replay::is_siege(game);
    if siege {
        let mut say = |text: String| ui.add(egui::Label::new(rt(text).size(11.5).color(pal().faint)).wrap());
        say("Siege gives Padloom its score itself: it saves a replay as each round ends, and the score is read from that. It shows once the first round is over. Match Replay has to be on in Siege's settings.".into());
        if let Some(s) = crate::livescore::current().filter(|_| open) {
            say(tf!("Score from the game now: {} to {}", s[0], s[1]));
        }
    }
    ui.add_space(6.0);
    for (name, about, colour) in [("Your team's colour", "A square of it shows beside your number", &mut s.my_colour), ("Their team's colour", "The same, beside their score", &mut s.their_colour)] {
        setting_row(ui, name, about, |ui| segmented(ui, colour, &crate::model::TeamColour::ALL));
    }
    if siege {
        toggle_row(ui, "Show the game's clock", "The time on the game's own clock beside the score. Siege doesn't give Padloom its clock, so this alone needs a picture of the game", &mut s.show_game_clock);
        if s.show_game_clock {
            screen_score_rows(ui, areas, game, true, open, snapshot);
        }
        return;
    }
    toggle_row(ui, "Show the game's clock", "The time on the game's own clock beside the score, and whether it is overtime. Read off the screen: draw a box round the clock below", &mut s.show_game_clock);
    screen_score_rows(ui, areas, game, false, open, snapshot);
}

/// A status of one's own making: its kind, its lines, its pictures and its buttons.
fn own_rows(ui: &mut egui::Ui, c: &mut crate::model::CustomPresence) {
    ui.horizontal(|ui| {
        ui.label(rt("Kind of status").color(pal().text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            segmented(ui, &mut c.kind, &[(ActivityKind::Competing, "Competing in"), (ActivityKind::Watching, "Watching"), (ActivityKind::Listening, "Listening to"), (ActivityKind::Playing, "Playing")]);
        });
    });
    ui.add_space(6.0);
    field(ui, "First line", "At least two letters", &mut c.details, "Ranked in {game}");
    field(ui, "Second line", "At least two letters", &mut c.state, "Score {score}");
    ui.label(rt("In any line: {game} is the game running, {score} the score Padloom reads under \"My game\" (\"3 – 1\"), {mine} and {theirs} its two sides, {time} the game's clock where Padloom reads one, {profile} your Padloom profile.").size(11.5).color(pal().faint));
    ui.add_space(8.0);
    section_title(ui, "Pictures");
    field(ui, "Large picture", "A link to a picture", &mut c.large_image, "https://… ending in .png, .jpg or .gif");
    field(ui, "Its hover text", "", &mut c.large_text, "Shown when the picture is pointed at");
    field(ui, "Small picture", "On the large one's corner", &mut c.small_image, "https://…");
    field(ui, "Its hover text", "", &mut c.small_text, "Shown when the small picture is pointed at");
    ui.label(rt("Discord fetches pictures itself, so a picture has to be on the internet: paste its link. A picture uploaded to your Discord application (Rich Presence → Art assets) works by its name instead.").size(11.5).color(pal().faint));
    ui.add_space(8.0);
    toggle_row(ui, "Show a clock", "Counts up from when the status went up", &mut c.show_time);
    ui.add_space(8.0);
    section_title(ui, "Buttons");
    for (i, b) in c.buttons.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(rt(tf!("Button {}", i + 1)).color(pal().text));
            ui.add(egui::TextEdit::singleline(&mut b.label).hint_text(tx("What it says")).desired_width(170.0).char_limit(32));
            ui.add(egui::TextEdit::singleline(&mut b.url).hint_text(tx("https://… where it goes")).desired_width(f32::INFINITY));
        });
        if !b.url.trim().is_empty() && !discord::link_ok(&b.url) {
            ui.label(rt("That link needs to start with https:// and have no spaces, or the button is left out.").size(11.5).color(pal().danger));
        } else if !b.url.trim().is_empty() && b.label.trim().is_empty() {
            ui.label(rt("Give the button something to say, or it is left out.").size(11.5).color(pal().danger));
        }
        ui.add_space(2.0);
    }
    ui.label(rt("Other people see the buttons on your profile; Discord may not show you your own.").size(11.5).color(pal().faint));
}

/// What is being drawn on the picture of the game.
struct Pick {
    tex: Option<(u64, egui::TextureHandle)>,
    /// The place whose boxes are being drawn, counted from 0.
    place: usize,
    /// The box being drawn: your score, their score, or the clock.
    which: usize,
    /// How far in the picture is zoomed (1 shows all of it), and the corner of the part showing,
    /// as shares of the picture.
    zoom: f32,
    corner: [f32; 2],
    /// The picture the zoom belongs to: a new picture starts whole again.
    shown: Option<u64>,
    /// Where the box being drawn began, as shares of the picture, and the box it replaces.
    from: Option<[f32; 2]>,
    before: crate::model::Area,
    /// The game a picture was last asked for.
    asked: Option<String>,
}

static PICK: std::sync::Mutex<Pick> = std::sync::Mutex::new(Pick { tex: None, place: 0, which: 0, zoom: 1.0, corner: [0.0, 0.0], shown: None, from: None, before: crate::model::Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }, asked: None });

/// The box dragged from one corner to the other. A slip of the mouse is too small to be a box:
/// the one that was there stays.
fn dragged(before: crate::model::Area, a: [f32; 2], b: [f32; 2]) -> crate::model::Area {
    let new = crate::model::Area { x: a[0].min(b[0]), y: a[1].min(b[1]), w: (a[0] - b[0]).abs(), h: (a[1] - b[1]).abs() };
    if new.is_set() { new } else { before }
}

/// A wait between looks as people say it: "1.5 s", "45 s", "2 min", "2 min 30 s".
fn every_text(secs: f32) -> String {
    if secs < 10.0 {
        return tf!("{} s", (secs * 2.0).round() / 2.0);
    }
    let whole = secs.round() as u32;
    match (whole / 60, whole % 60) {
        (0, s) => tf!("{s} s"),
        (m, 0) => tf!("{m} min"),
        (m, s) => tf!("{m} min {s} s"),
    }
}

/// What someone typed for the wait, in seconds: "90", "45 s", "2 min", "2:30" or "2 min 30 s".
fn every_secs(text: &str) -> Option<f64> {
    let t = text.trim().to_lowercase().replace(',', ".");
    if let Some((m, s)) = t.split_once(':') {
        return Some(m.trim().parse::<f64>().ok()? * 60.0 + s.trim().parse::<f64>().ok()?);
    }
    let numbers: Vec<f64> = t.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter_map(|n| n.parse().ok()).collect();
    match numbers[..] {
        [n] if t.contains('m') => Some(n * 60.0),
        [n] => Some(n),
        [m, s] => Some(m * 60.0 + s),
        _ => None,
    }
}

/// Reading a game's score off the screen: a picture of the game to draw the two areas on, and
/// what Padloom reads in them. `open` is whether it is the game running.
fn screen_score_rows(ui: &mut egui::Ui, all: &mut Vec<ScoreAreas>, game: &str, clock_only: bool, open: bool, snapshot: bool) {
    use crate::model::{Area, ScorePlace};
    use crate::screenscore;
    // Dev aid, for a test picture of the page: a picture file stands in for the one taken of
    // the game, with boxes on it: "file|x y w h x y w h x y w h", as shares of the picture, and
    // further places after semicolons, the last of which is the one picked. With no file named,
    // the boxes are saved ones and no picture has been taken yet.
    let mut posed;
    let all = match std::env::var("PADLOOM_SNAPSHOT_SCORE").ok().filter(|_| snapshot) {
        Some(spec) => {
            let (path, boxes) = spec.split_once('|').unwrap_or((&spec, ""));
            let places: Vec<ScorePlace> = boxes
                .split(';')
                .map(|one| {
                    let n: Vec<f32> = one.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                    let area = |k: usize| n.get(k * 4..k * 4 + 4).map_or(Area::default(), |b| Area { x: b[0], y: b[1], w: b[2], h: b[3] });
                    ScorePlace { mine: area(0), theirs: area(1), clock: area(2) }
                })
                .collect();
            PICK.lock().unwrap_or_else(|e| e.into_inner()).place = places.len() - 1;
            screenscore::set_still(path, game);
            posed = vec![ScoreAreas { game: game.into(), ..Default::default() }];
            posed[0].set_places(&places);
            &mut posed
        }
        None => all,
    };
    let note = |ui: &mut egui::Ui, text: String, col: egui::Color32| {
        ui.add(egui::Label::new(rt(text).size(11.5).color(col)).wrap());
    };
    ui.add_space(6.0);
    ui.label(rt(if clock_only { "Read the clock off the screen" } else { "Read the score off the screen" }).color(pal().text));
    note(ui, if clock_only { "Show Padloom where the game puts its clock, and it reads it there while the game is in front. It only looks at that spot of the screen: the game isn't touched, and nothing is saved or sent." } else { "Show Padloom where the game puts each team's number, and its clock if you want that too, and it reads them there while the game is in front. It only looks at those spots of the screen: the game isn't touched, and nothing is saved or sent." }.into(), pal().faint);
    if let Some(why) = screenscore::trouble() {
        note(ui, why, pal().danger);
    }
    ui.add_space(4.0);
    let left = screenscore::picture_in();
    ui.horizontal(|ui| {
        let text = left.map_or("Take a picture of the game in 5 seconds".to_string(), |s| tf!("Taking the picture in {}…", s.ceil().max(1.0) as u32));
        if ui.add_enabled(left.is_none() && !snapshot, primary_button(&text)).clicked() {
            screenscore::take_picture_in(Duration::from_secs(5));
            PICK.lock().unwrap_or_else(|e| e.into_inner()).asked = Some(game.to_string());
        }
        // Wrapped: a line wider than the window would push the picture past its edge.
        note(ui, if clock_only { "Click, switch to the game, and have the clock showing. The picture is of the game alone, whatever else is open over it." } else { "Click, switch to the game, and have the score showing. The picture is of the game alone, whatever else is open over it." }.into(), pal().faint);
    });
    if left.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
    // The picture comes before the rows that only show once a game's boxes are drawn, so a box
    // being drawn never moves the picture under the mouse.
    score_picture(ui, all, game, clock_only, snapshot);
    if clock_only {
        if let Some(c) = screenscore::current_clock().filter(|_| open) {
            let g = game;
            note(ui, tf!("Reading from {g} now: the clock says {}.", c.text()), pal().teal);
        }
        return;
    }
    if let Some(a) = all.iter_mut().find(|a| a.game == game && a.reads_score()) {
        screen_score_timing(ui, a, open);
    }
}

/// How often a game set up is looked at, and what is being read now.
fn screen_score_timing(ui: &mut egui::Ui, a: &mut ScoreAreas, open: bool) {
    use crate::screenscore;
    let note = |ui: &mut egui::Ui, text: String, col: egui::Color32| {
        ui.add(egui::Label::new(rt(text).size(11.5).color(col)).wrap());
    };
    // Watched the whole time, or looked at every so often: a fast game every couple of seconds, a
    // slow one far less often.
    setting_row(ui, "Watch the score", "Live keeps an eye on the score the whole time, so Discord has a change within a few seconds. On a timer, Padloom only looks every so often", |ui| {
        segmented(ui, &mut a.live, &[(false, "On a timer"), (true, "Live")]);
    });
    if !a.live {
        setting_row(ui, "Check every", "How long Padloom waits between looks at the score. A new number is checked once more straight away before it counts", |ui| {
            let slider = egui::Slider::new(&mut a.every_secs, ScoreAreas::EVERY).logarithmic(true).custom_formatter(|s, _| every_text(s as f32)).custom_parser(|t| every_secs(t));
            ui.add(slider);
        });
    }
    if !open {
        return;
    }
    let g = &a.game;
    if let Some(s) = screenscore::current() {
        // With several places, which one it came from says whether the order suits the game.
        let text = match screenscore::current_place().filter(|_| !a.more.is_empty()) {
            Some(p) => tf!("Reading from {g} now, in place {}: you {}, them {}.", p + 1, s[0], s[1]),
            None => tf!("Reading from {g} now: you {}, them {}.", s[0], s[1]),
        };
        note(ui, text, pal().teal);
    } else if let Some(c) = screenscore::current_clock() {
        note(ui, tf!("Reading from {g} now: the clock says {}.", c.text()), pal().teal);
    } else {
        note(ui, tf!("Nothing read from {g} yet. It reads while the game is in front and the score is showing, and waits to see the same numbers twice."), pal().faint);
    }
}

/// Which of the game's places is being drawn, and the buttons to add one and take one away.
fn score_places(ui: &mut egui::Ui, places: &mut Vec<crate::model::ScorePlace>, pick: &mut Pick, clock_only: bool) {
    let names: Vec<String> = (1..=places.len()).map(|n| tf!("Place {}", n)).collect();
    let options: Vec<(usize, &str)> = names.iter().enumerate().map(|(i, n)| (i, n.as_str())).collect();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        if places.len() > 1 {
            segmented(ui, &mut pick.place, &options);
        }
        if places.len() < crate::model::ScoreAreas::PLACES && ui.add(ghost_button("Add another place")).clicked() {
            places.push(Default::default());
            (pick.place, pick.which) = (places.len() - 1, 0);
        }
        if places.len() > 1 && ui.add(ghost_button("Remove this place")).clicked() {
            places.remove(pick.place);
            pick.place = pick.place.min(places.len() - 1);
        }
    });
    if clock_only {
        return;
    }
    let about = if places.len() > 1 {
        "Padloom looks at the places in order and uses the first where it finds both numbers. Take the picture while the score shows in the place you are drawing."
    } else {
        "Does the game show the score somewhere else too, such as on its scoreboard? Add that as another place."
    };
    ui.add(egui::Label::new(rt(about).size(11.5).color(pal().faint)).wrap());
}

/// A game's boxes already drawn, on a blank screen: a picture of a game lasts only as long as Padloom
/// runs, and without this the page would look as if nothing had been kept.
fn saved_places(ui: &mut egui::Ui, all: &mut [ScoreAreas], game: &str, clock_only: bool) {
    use crate::model::Area;
    let shown = |k: usize| k == 2 || !clock_only;
    let Some(saved) = all.iter_mut().find(|a| a.game == game && a.places().iter().any(|p| (0..3).any(|k| shown(k) && p.boxes()[k].is_set()))) else { return };
    let note = |ui: &mut egui::Ui, text: &str, col: egui::Color32| {
        ui.add(egui::Label::new(rt(text).size(11.5).color(col)).wrap());
    };
    ui.add_space(10.0);
    ui.label(rt("Your saved places").color(pal().text));
    note(ui, "Kept on this PC, through restarts and updates, and read whenever the game is in front. To change them, take a picture of the game.", pal().faint);
    if !saved.is_ready() {
        note(ui, "One of the two score boxes is missing, so there is no score to read. Take a picture and draw it.", pal().face_y);
    }
    ui.add_space(4.0);
    let kinds = [("Your score", pal().teal), ("Their score", pal().face_y), ("Game clock", pal().accent)];
    let places = saved.places();
    let wide = ui.available_width().min(520.0);
    let (rect, _) = ui.allocate_exact_size(vec2(wide, (wide * 9.0 / 16.0).round()), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect(rect.shrink(0.5), Rounding::same(6.0), pal().inset, Stroke::new(1.0_f32, pal().border));
    for (n, place) in places.iter().enumerate() {
        let on_screen = |a: Area| egui::Rect::from_min_size(rect.min + vec2(a.x * rect.width(), a.y * rect.height()), vec2(a.w * rect.width(), a.h * rect.height()));
        for (k, area) in place.boxes().into_iter().enumerate().filter(|(k, a)| shown(*k) && a.is_set()) {
            p.rect(on_screen(area), Rounding::same(2.0), kinds[k].1.gamma_multiply(0.25), Stroke::new(1.5_f32, kinds[k].1));
        }
        if let (true, Some(first)) = (places.len() > 1, place.boxes().into_iter().enumerate().find(|(k, a)| shown(*k) && a.is_set()).map(|b| b.1)) {
            let r = on_screen(first);
            // Under the box, or over it where there is no room under.
            let (spot, side) = if r.bottom() + 16.0 < rect.bottom() { (r.left_bottom() + vec2(0.0, 2.0), egui::Align2::LEFT_TOP) } else { (r.left_top() - vec2(0.0, 2.0), egui::Align2::LEFT_BOTTOM) };
            p.text(spot, side, tf!("Place {}", n + 1), egui::FontId::new(11.0, semibold()), pal().muted);
        }
    }
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(14.0, 4.0);
        for (k, (kind, col)) in kinds.into_iter().enumerate() {
            if shown(k) && places.iter().any(|p| p.boxes()[k].is_set()) {
                ui.label(rt(kind).size(12.0).color(col));
            }
        }
    });
    if ui.add(ghost_button("Forget this game's boxes")).clicked() {
        *saved = ScoreAreas { game: game.to_string(), ..Default::default() };
    }
}

/// The picture of the game and the boxes drawn on it.
fn score_picture(ui: &mut egui::Ui, all: &mut Vec<ScoreAreas>, game: &str, clock_only: bool, snapshot: bool) {
    use crate::model::Area;
    use crate::screenscore;
    let note = |ui: &mut egui::Ui, text: String, col: egui::Color32| {
        ui.add(egui::Label::new(rt(text).size(11.5).color(col)).wrap());
    };
    let mut pick = PICK.lock().unwrap_or_else(|e| e.into_inner());
    // A picture of another game is not one to draw this game's boxes on.
    let still = match screenscore::still() {
        Some(s) if s.game.as_deref() == Some(game) => s,
        other => {
            if let Some(s) = other.filter(|_| pick.asked.as_deref() == Some(game)) {
                let text = match &s.game {
                    Some(g) => tf!("That picture is of {g}, not {game}. Open {game} and take it again, or choose {g} at the top."),
                    None => "No game was running when that picture was taken. Start the game and take it again.".to_string(),
                };
                note(ui, text, pal().danger);
            }
            return saved_places(ui, all, game, clock_only);
        }
    };
    if pick.tex.as_ref().is_none_or(|t| t.0 != still.id) {
        let image = egui::ColorImage::from_rgba_unmultiplied([still.shot.w, still.shot.h], &still.shot.rgba);
        pick.tex = Some((still.id, ui.ctx().load_texture("score-picture", image, egui::TextureOptions::LINEAR)));
    }
    let at = all.iter().position(|a| a.game == game).unwrap_or_else(|| {
        all.push(ScoreAreas { game: game.to_string(), ..Default::default() });
        all.len() - 1
    });
    let own = &mut all[at];
    let Some(tex) = pick.tex.as_ref().map(|t| t.1.id()) else { return };
    ui.add_space(10.0);
    ui.label(rt(tf!("{game}: show Padloom where each one is")).color(pal().text));
    ui.add_space(4.0);
    let shown = |k: usize| k == 2 || !clock_only;
    let mut places = own.places();
    pick.place = pick.place.min(places.len() - 1);
    score_places(ui, &mut places, &mut pick, clock_only);
    if clock_only {
        pick.which = 2;
    }
    if places != own.places() {
        own.set_places(&places);
    }
    let mut areas = places[pick.place].boxes();
    for k in (0..3).filter(|k| !shown(*k)) {
        areas[k] = Area::default();
    }
    let read = if !areas.iter().any(|a| a.is_set()) || pick.from.is_some() {
        None
    } else if snapshot {
        Some(screenscore::check_now(&still.shot, areas))
    } else {
        screenscore::check(areas);
        screenscore::checked(areas)
    };
    let kinds = [("Your score", pal().teal), ("Their score", pal().face_y), ("Game clock", pal().accent)];
    ui.add_space(8.0);
    note(ui, if clock_only { "Drag a box round the clock in the picture. What is in the box, and what Padloom reads there, shows here." } else { "Pick one, then drag a box round it in the picture. Each one shows what is in its box and what Padloom reads there." }.into(), pal().faint);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        // Three in a row where their words fit, else two and one.
        let room = ui.available_width();
        let third = ((room - 16.0) / 3.0).floor();
        let wide = if third >= 240.0 { third } else { ((room - 8.0) / 2.0).floor() }.clamp(190.0, 300.0);
        for (k, (name, col)) in kinds.into_iter().enumerate().filter(|(k, _)| shown(*k)) {
            let on = pick.which == k;
            let (rect, resp) = ui.allocate_exact_size(vec2(wide, 88.0), egui::Sense::click());
            let p = ui.painter_at(rect);
            let rect = rect.shrink(1.0);
            p.rect(rect, Rounding::same(8.0), if on { pal().card_hi } else { pal().card }, Stroke::new(if on { 2.0_f32 } else { 1.0 }, if on { col } else { pal().border }));
            // What is in the box, as big as fits.
            let pic = egui::Rect::from_min_size(rect.min + vec2(10.0, 12.0), vec2(84.0, 64.0));
            p.rect_filled(pic, Rounding::same(4.0), egui::Color32::from_rgb(8, 9, 12));
            let a = areas[k];
            if a.is_set() {
                let shape = (a.w * still.shot.w as f32) / (a.h * still.shot.h as f32).max(1.0);
                let size = if shape > pic.width() / pic.height() { vec2(pic.width(), pic.width() / shape) } else { vec2(pic.height() * shape, pic.height()) };
                p.image(tex, egui::Rect::from_center_size(pic.center(), size), egui::Rect::from_min_size(egui::pos2(a.x, a.y), vec2(a.w, a.h)), egui::Color32::WHITE);
            }
            let value = read.map(|r| if k < 2 { r.score[k].map(|n| n.to_string()) } else { r.clock.map(|c| c.text()) });
            let (big, small, big_col) = match (a.is_set(), value) {
                (false, _) => ("\u{2013}".to_string(), if k == 2 && !clock_only { "Not needed: no box yet" } else { "No box yet" }, pal().faint),
                (true, None) => ("\u{2026}".to_string(), "Reading", pal().faint),
                (true, Some(Some(v))) => (v, "Padloom reads this", pal().text),
                (true, Some(None)) => ("?".to_string(), if k == 2 { "No clock found in the box" } else { "No number found in the box" }, pal().danger),
            };
            let x = pic.right() + 10.0;
            p.text(egui::pos2(x, rect.top() + 11.0), egui::Align2::LEFT_TOP, ts(name), egui::FontId::new(12.0, semibold()), col);
            p.text(egui::pos2(x, rect.top() + 28.0), egui::Align2::LEFT_TOP, big, egui::FontId::new(24.0, semibold()), big_col);
            p.text(egui::pos2(x, rect.bottom() - 10.0), egui::Align2::LEFT_BOTTOM, ts(small), egui::FontId::new(11.0, egui::FontFamily::Proportional), pal().faint);
            if resp.on_hover_text(tx("Pick it, then drag a box round it in the picture")).clicked() {
                pick.which = k;
            }
        }
    });
    // What to make of the reading is said under the picture: it comes and goes as a box is drawn.
    let mut verdict = None;
    if let Some(r) = read {
        let scores = clock_only || (areas[0].is_set() && areas[1].is_set() && r.score.iter().all(|n| n.is_some()));
        if scores && (!areas[2].is_set() || r.clock.is_some()) {
            verdict = Some(("If those are what the picture shows, you're done.", pal().teal));
        } else if areas.iter().zip([r.score[0].is_some(), r.score[1].is_some(), r.clock.is_some()]).any(|(a, got)| a.is_set() && !got) {
            verdict = Some(("Where nothing is found, draw the box again with a little room all round and nothing else inside it. Some scoreboards' lettering Windows cannot read at all.", pal().face_y));
        }
    } else if areas.iter().any(|a| a.is_set()) {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        let which = pick.which;
        if ui.add_enabled(areas[which].is_set(), ghost_button("Clear this box")).clicked() {
            *places[pick.place].box_mut(which) = Area::default();
            own.set_places(&places);
        }
        if ui.add(ghost_button("Forget this game's boxes")).clicked() {
            *own = ScoreAreas { game: game.to_string(), ..Default::default() };
            pick.place = 0;
        }
    });
    note(ui, "Scroll over the picture to zoom in and out. Hold the right mouse button to move it.".into(), pal().faint);
    if !clock_only {
        note(ui, "Keep each box inside the number's own panel. If the clock grows into the score in overtime, keep that side of the score's box close to the digit: what the edge of a box cuts through is left out. If the picture is black, set the game to borderless or windowed and take it again.".into(), pal().faint);
    }
    ui.add_space(4.0);
    // The whole picture, as wide as the page. The wheel zooms on the spot under the mouse, and
    // the right button moves the picture about; the left one draws.
    let wide = ui.available_width();
    let size = vec2(wide, wide * still.shot.h as f32 / still.shot.w.max(1) as f32);
    if pick.shown != Some(still.id) {
        pick.shown = Some(still.id);
        pick.zoom = 1.0;
        pick.corner = [0.0, 0.0];
    }
    {
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let over = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
        let turned = if over.is_some() { ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta).y) } else { 0.0 };
        if let (Some(at), true) = (over, turned != 0.0) {
            // The spot under the mouse stays under it.
            let spot = [(at.x - rect.left()) / rect.width(), (at.y - rect.top()) / rect.height()];
            let held = [pick.corner[0] + spot[0] / pick.zoom, pick.corner[1] + spot[1] / pick.zoom];
            pick.zoom = (pick.zoom * (turned / 240.0).exp()).clamp(1.0, 12.0);
            pick.corner = [held[0] - spot[0] / pick.zoom, held[1] - spot[1] / pick.zoom];
        }
        if resp.dragged_by(egui::PointerButton::Secondary) {
            let moved = resp.drag_delta();
            pick.corner = [pick.corner[0] - moved.x / rect.width() / pick.zoom, pick.corner[1] - moved.y / rect.height() / pick.zoom];
        }
        let room = 1.0 - 1.0 / pick.zoom;
        pick.corner = [pick.corner[0].clamp(0.0, room), pick.corner[1].clamp(0.0, room)];
        let (zoom, corner) = (pick.zoom, pick.corner);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, Rounding::same(4.0), egui::Color32::from_rgb(8, 9, 12));
        p.image(tex, rect, egui::Rect::from_min_size(egui::pos2(corner[0], corner[1]), vec2(1.0 / zoom, 1.0 / zoom)), egui::Color32::WHITE);
        let share = |pos: egui::Pos2| [(corner[0] + (pos.x - rect.left()) / rect.width() / zoom).clamp(0.0, 1.0), (corner[1] + (pos.y - rect.top()) / rect.height() / zoom).clamp(0.0, 1.0)];
        let drawing = resp.dragged_by(egui::PointerButton::Primary) || (resp.drag_stopped() && pick.from.is_some());
        if resp.drag_started_by(egui::PointerButton::Primary) {
            pick.from = resp.interact_pointer_pos().map(share);
            pick.before = places[pick.place].boxes()[pick.which];
        }
        if let (Some(a), Some(b)) = (pick.from, resp.interact_pointer_pos().map(share)) {
            if drawing {
                *places[pick.place].box_mut(pick.which) = dragged(pick.before, a, b);
                own.set_places(&places);
            }
        }
        if resp.drag_stopped() {
            pick.from = None;
        }
        let on_page = |area: Area| egui::Rect::from_min_size(rect.min + vec2((area.x - corner[0]) * zoom * rect.width(), (area.y - corner[1]) * zoom * rect.height()), vec2(area.w * zoom * rect.width(), area.h * zoom * rect.height()));
        // The other places stand faintly behind, so two are not drawn over the same spot unawares.
        for (n, place) in places.iter().enumerate().filter(|(n, _)| *n != pick.place) {
            for (k, area) in place.boxes().into_iter().enumerate().filter(|(k, a)| shown(*k) && a.is_set()).map(|b| b.1).enumerate() {
                let (r, col) = (on_page(area), egui::Color32::from_white_alpha(120));
                p.rect_stroke(r, Rounding::same(2.0), Stroke::new(1.0_f32, col));
                if k == 0 {
                    p.text(r.left_bottom() + vec2(0.0, 2.0), egui::Align2::LEFT_TOP, tf!("Place {}", n + 1), egui::FontId::new(11.0, semibold()), col);
                }
            }
        }
        for (k, (area, name)) in places[pick.place].boxes().into_iter().zip(["You", "Them", "Clock"]).enumerate() {
            if shown(k) && area.is_set() {
                let col = kinds[k].1;
                let r = on_page(area);
                p.rect_stroke(r, Rounding::same(2.0), Stroke::new(if pick.which == k { 2.5_f32 } else { 1.5 }, col));
                p.text(r.left_top() - vec2(0.0, 2.0), egui::Align2::LEFT_BOTTOM, ts(name), egui::FontId::new(12.0, semibold()), col);
            }
        }
    }
    if let Some((text, col)) = verdict {
        note(ui, text.into(), col);
    }
    ui.add_space(6.0);
}

/// How the status will look on Discord, near enough: the title, the picture, the lines, the
/// clock and the buttons.
fn preview(ui: &mut egui::Ui, title: &str, act: Option<&Activity>, why_not: &str) {
    let width = ui.available_width().min(340.0);
    let Some(a) = act else {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 96.0), egui::Sense::hover());
        ui.painter().rect(rect, Rounding::same(10.0), pal().inset, Stroke::new(1.0_f32, pal().border));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, ts(why_not), egui::FontId::proportional(12.5), pal().muted);
        return;
    };
    let buttons = a.buttons.len() as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 118.0 + buttons * 36.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect(rect, Rounding::same(10.0), pal().inset, Stroke::new(1.0_f32, pal().border));
    let x = rect.left() + 14.0;
    p.text(egui::pos2(x, rect.top() + 18.0), egui::Align2::LEFT_CENTER, ts(format!("{} {title}", a.kind.label())), egui::FontId::new(11.5, semibold()), pal().muted);
    // The picture: Padloom can't fetch it, so its place is marked.
    let tile = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 34.0), vec2(64.0, 64.0));
    let mut text_x = x;
    if a.large_image.is_some() {
        p.rect_filled(tile, Rounding::same(8.0), pal().card_hi);
        p.text(tile.center(), egui::Align2::CENTER_CENTER, ts("picture"), egui::FontId::proportional(10.5), pal().faint);
        if a.small_image.is_some() {
            let c = tile.right_bottom() - vec2(4.0, 4.0);
            p.circle_filled(c, 12.0, pal().inset);
            p.circle_filled(c, 9.5, pal().accent_dim);
        }
        text_x = tile.right() + 12.0;
    }
    let clip = p.with_clip_rect(egui::Rect::from_min_max(egui::pos2(text_x, rect.top()), egui::pos2(rect.right() - 12.0, rect.bottom())));
    let mut y = tile.top() + 9.0;
    clip.text(egui::pos2(text_x, y), egui::Align2::LEFT_CENTER, ts(title), egui::FontId::new(14.0, semibold()), pal().text);
    for line in [&a.details, &a.state].into_iter().flatten() {
        y += 18.0;
        clip.text(egui::pos2(text_x, y), egui::Align2::LEFT_CENTER, ts(line), egui::FontId::proportional(12.5), pal().text.gamma_multiply(0.85));
    }
    if let Some(start) = a.start {
        y += 18.0;
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()).saturating_sub(start);
        clip.text(egui::pos2(text_x, y), egui::Align2::LEFT_CENTER, ts(format!("{}:{:02}", secs / 60, secs % 60)), egui::FontId::new(12.0, semibold()), pal().teal);
    }
    for (i, (label, _)) in a.buttons.iter().enumerate() {
        let b = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 110.0 + i as f32 * 36.0), vec2(width - 28.0, 30.0));
        p.rect_filled(b, Rounding::same(6.0), pal().card_hi);
        p.text(b.center(), egui::Align2::CENTER_CENTER, ts(label), egui::FontId::new(12.5, semibold()), pal().text);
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
            ui.add(egui::Label::new(rt("Padloom presses Discord's own shortcuts: Ctrl+Shift+M for mute and Ctrl+Shift+D for deafen. They work as they are while Discord is the window in front. To use them inside a game, teach Discord each one once: click Send in 3 seconds here, then in Discord open Settings → Keybinds → Add a Keybind, choose Toggle Mute (or Toggle Deafen), click Record Keybind and wait for the keys to arrive.").size(12.0).color(pal().muted)).wrap());
            ui.add_space(8.0);
            for (name, key, vk) in [("Toggle mute", "Ctrl+Shift+M", DiscordKey::Mute), ("Toggle deafen", "Ctrl+Shift+D", DiscordKey::Deafen)] {
                let id = egui::Id::new(("discord-send", key));
                let sent: Option<Instant> = ui.data(|d| d.get_temp(id));
                let left = sent.map(|t| SEND_AFTER.saturating_sub(t.elapsed())).filter(|l| !l.is_zero());
                let bound = on_button(&self.edit, vk);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(rt(format!("{name} · {key}")).color(pal().text));
                        let about = match bound {
                            Some(b) => tf!("On {} in set {} of {}", self.kind.label(b), set + 1, self.edit.name),
                            None if vk == DiscordKey::Mute => "Not on a button yet".to_string(),
                            None => "On any button: Add action, then Discord, in the Controller tab".to_string(),
                        };
                        ui.label(rt(about).size(11.5).color(pal().faint));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match left {
                            Some(l) => {
                                ui.label(rt(tf!("Pressing {key} in {}…", l.as_secs() + 1)).color(pal().teal));
                                ui.ctx().request_repaint_after(Duration::from_millis(100));
                            }
                            None => {
                                if ui.add(ghost_button("Send in 3 seconds")).on_hover_text(tf!("Presses {key} once, three seconds from now")).clicked() {
                                    send_soon(vk);
                                    ui.data_mut(|d| d.insert_temp(id, Instant::now()));
                                }
                            }
                        }
                        if vk == DiscordKey::Mute && bound != Some(Btn::Misc1) {
                            let taken = self.edit.sets[set].buttons.get(&Btn::Misc1).is_some_and(|b| !b.is_empty());
                            let text = if taken { tf!("Replace what the {button} button does") } else { tf!("Put it on the {button} button") };
                            if ui.add(primary_button(&text)).on_hover_text(tf!("In set {} of {}", set + 1, self.edit.name)).clicked() {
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
            self.notify(tf!("The {button} button now mutes Discord"), false);
        }
    }

    /// Notes which games are open, whichever page is showing.
    pub(super) fn notice_games(&mut self, cfg: &mut Config) {
        if self.snapshot.is_some() || !(cfg.discord.enabled || cfg.match_card.on) {
            self.games.open.clear();
            return;
        }
        self.games.notice(&mut cfg.discord, &crate::platform::running_games(), Instant::now());
    }

    /// The games to choose from. Looking whether each is still there is done every few seconds.
    fn games_listed(&mut self, d: &DiscordCfg) -> Vec<String> {
        if self.snapshot.is_some() {
            let found = self.games_found().unwrap_or_default().into_iter().map(|g| g.name).chain([SHOWN_GAME.to_string()]);
            return games_to_list(found.collect(), &DiscordCfg::default(), |_| true);
        }
        if let Some((_, list)) = self.games.list.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(3)) {
            return list.clone();
        }
        let list = games_to_list(crate::games::names_found().unwrap_or_default(), d, |path| std::path::Path::new(path).exists());
        self.games.list = Some((Instant::now(), list.clone()));
        list
    }

    /// Keeps Discord told of what to show. Runs every frame; the connection does the waiting.
    pub(super) fn discord_tick(&mut self, cfg: &Config, status: &Status) {
        if self.snapshot.is_some() {
            return;
        }
        // The card after a match is made from the same score, whether Discord is told of it or not.
        let (card, d) = (cfg.match_card.on, &cfg.discord);
        let game = if d.enabled || card { crate::platform::running_game() } else { None };
        // The game's own score, where it gives one, comes before the one read off the screen.
        // Siege's comes from the replays it saves, and its card is made from them by itself.
        let siege = game.as_deref().is_some_and(crate::replay::is_siege);
        let shown = d.enabled && d.of(game.as_deref()).show_score;
        crate::livescore::sync(|g| (d.enabled || card) && d.of(Some(g.name())).live_score, siege && shown, game.as_deref());
        let wanted = shown || (card && !siege);
        crate::screenscore::sync(game.as_deref().filter(|_| wanted).and_then(|g| ScoreAreas::for_game(&d.score_areas, g)));
        let score = crate::livescore::score();
        // The clock moves every second and Discord takes only so many changes: the one shown
        // is renewed every few seconds.
        let read = crate::livescore::clock();
        if self.game_clock.as_ref().is_none_or(|(at, was)| read.is_none() || was.overtime != read.is_some_and(|c| c.overtime) || at.elapsed() >= Duration::from_secs(6)) {
            self.game_clock = read.map(|c| (Instant::now(), c));
        }
        let clock = self.game_clock.map(|c| c.1);
        discord::set(discord::activity(&cfg.discord, &Vars { game: game.as_deref(), score, score_line: crate::livescore::current_line(), clock, profile: &status.effective_profile }));
    }

    pub(super) fn discord_page(&mut self, ctx: &egui::Context, cfg: &mut Config, status: &Status) {
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            self.header(ui, "Discord", cfg);
            ui.label(rt("What shows under your name on Discord while Padloom runs: the game you are playing and its score, or a status you make yourself.").size(12.0).color(pal().muted));
            ui.add_space(8.0);
            // Dev aid: a snapshot shows made-up settings (PADLOOM_SNAPSHOT_DISCORD=own for a status
            // of one's own, =clock with the game's clock on; PADLOOM_SNAPSHOT_GAME= the game chosen, or none), never the real ones.
            let mut demo = DiscordCfg { enabled: true, start: StatusCfg { app_id: "1234567890123456789".into(), ..Default::default() }, ..Default::default() };
            if std::env::var("PADLOOM_SNAPSHOT_DISCORD").is_ok_and(|v| v == "own") {
                demo.start.mode = PresenceMode::Custom;
                demo.start.custom = crate::model::CustomPresence { kind: ActivityKind::Competing, details: "Ranked in {game}".into(), state: "Score {score}".into(), large_image: "https://example.com/me.png".into(), large_text: "Diamond II".into(), small_image: "https://example.com/rank.png".into(), buttons: [crate::model::PresenceButton { label: "Watch me live".into(), url: "https://twitch.tv/example".into() }, crate::model::PresenceButton { label: "My clips".into(), url: "https://youtube.com/@example".into() }], ..Default::default() };
            }
            demo.start.show_game_clock = std::env::var("PADLOOM_SNAPSHOT_DISCORD").is_ok_and(|v| v == "clock");
            let snapshot = self.snapshot.is_some();
            let list = self.games_listed(&cfg.discord);
            let d = if snapshot { &mut demo } else { &mut cfg.discord };
            let open: Vec<String> = if snapshot { vec![SHOWN_GAME.to_string()] } else { crate::platform::running_games().into_iter().map(|g| g.0).collect() };
            // The one the status is about, and the one whose settings are open here.
            let game = open.first().cloned();
            let mut chosen = match (&self.games.chosen, std::env::var("PADLOOM_SNAPSHOT_GAME").ok().filter(|_| snapshot)) {
                (_, Some(g)) => Some(g).filter(|g| g != "none"),
                (Some(c), _) => c.clone(),
                // Until a game is opened or chosen, it is the last one played.
                _ => game.clone().or_else(|| d.seen.iter().map(|s| &s.0).find(|g| list.contains(g)).or(list.first()).cloned()),
            };
            page_scroll(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    toggle_row(ui, "Show on Discord", "Needs the Discord app running on this PC. Off shows nothing.", &mut d.enabled);
                    if d.enabled {
                        let (text, col) = match (discord::app_id(d.of(game.as_deref())), discord::link()) {
                            (None, _) => ("Needs an Application ID (below) before anything can show.".to_string(), pal().danger),
                            (_, Link::Connected(name)) => (tf!("Connected to Discord as {name}."), pal().teal),
                            (_, Link::NoDiscord) => ("Waiting for Discord: open the Discord app on this PC.".to_string(), pal().muted),
                            (_, Link::Refused(why)) => (tf!("Discord said no: {why}"), pal().danger),
                            (_, Link::Off) => ("Nothing to show right now.".to_string(), pal().muted),
                        };
                        ui.label(rt(text).size(12.0).color(col));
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
                            let was = chosen.clone();
                            game_menu(ui, &list, &open, &mut chosen);
                            if chosen != was {
                                self.games.chosen = Some(chosen.clone());
                            }
                        });
                    });
                    ui.add(egui::Label::new(rt("Every game has its own settings: choose whose these are. Opening a game brings up its settings by itself. A game that isn't in the list joins it once you have opened it with Padloom running.").size(12.0).color(pal().muted)).wrap());
                    ui.add_space(8.0);
                    let mut s = StatusCfg { game: chosen.clone().unwrap_or_default(), ..d.of(chosen.as_deref()).clone() };
                    let before = s.clone();
                    let areas = &mut d.score_areas;
                    // What is being typed for one game has nothing to do with the next one's.
                    ui.push_id(&chosen, |ui| {
                        segmented(ui, &mut s.mode, &[(PresenceMode::Game, "My game, with Padloom"), (PresenceMode::Custom, "My own status")]);
                        ui.add_space(8.0);
                        let needs_id = s.mode == PresenceMode::Custom || discord::PADLOOM_APP_ID.is_empty();
                        if needs_id {
                            field(ui, "Application ID", "From your Discord application", &mut s.app_id, "A long number, such as 1234567890123456789");
                            ui.horizontal_wrapped(|ui| {
                                ui.label(rt("The title people see (\"Playing …\") is the name of a Discord application. Make one, name it what the title should say, and paste its Application ID here.").size(12.0).color(pal().muted));
                                if ui.add(ghost_button("Open Discord's developer page")).clicked() {
                                    crate::platform::open_url(discord::PORTAL);
                                }
                            });
                            ui.add_space(8.0);
                        }
                        match s.mode {
                            PresenceMode::Game => match chosen.as_deref() {
                                Some(g) => game_rows(ui, &mut s, areas, g, game.as_deref() == Some(g), snapshot),
                                None => {
                                    toggle_row(ui, "Only while a game is running", "Off = shows \"Not in a game\" the rest of the time", &mut s.only_in_game);
                                    if !s.only_in_game {
                                        toggle_row(ui, "Show a clock", "Counts up from when the status went up", &mut s.show_time);
                                    }
                                }
                            },
                            PresenceMode::Custom => own_rows(ui, &mut s.custom),
                        }
                    });
                    if s != before {
                        *d.of_mut(chosen.as_deref()) = s;
                    }
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "How it will look");
                    ui.add_space(6.0);
                    let s = d.of(chosen.as_deref());
                    // What is showing now, or for a game that isn't open what would be.
                    let real = chosen == game && !snapshot;
                    let shown = if real {
                        let vars = Vars { game: game.as_deref(), score: crate::livescore::score(), score_line: crate::livescore::current_line(), clock: crate::livescore::clock(), profile: &status.effective_profile };
                        discord::activity(d, &vars).map(|x| x.1)
                    } else {
                        example(d, chosen.as_deref(), &status.effective_profile)
                    };
                    let title = if s.mode == PresenceMode::Game && !discord::PADLOOM_APP_ID.is_empty() { "Padloom" } else { "your application's name" };
                    let why_not = if discord::app_id(s).is_none() { "Add an Application ID to see it" } else { "Nothing shows until a game is running" };
                    preview(ui, title, shown.as_ref(), why_not);
                    if chosen.is_some() && chosen != game && shown.is_some() {
                        ui.add_space(4.0);
                        ui.label(rt("An example, with made-up numbers.").size(11.5).color(pal().faint));
                    }
                    if real && shown.as_ref().is_some_and(|a| a.start.is_some()) {
                        ui.ctx().request_repaint_after(Duration::from_secs(1));
                    }
                });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slip_of_the_mouse_keeps_the_box_that_was_there() {
        let old = crate::model::Area { x: 0.55, y: 0.01, w: 0.03, h: 0.05 };
        // A click that moved two dots, and one that drew a line.
        assert_eq!(dragged(old, [0.561, 0.024], [0.563, 0.0258]), old);
        assert_eq!(dragged(old, [0.2, 0.3], [0.4, 0.301]), old);
        // A real box, from any corner.
        let new = dragged(old, [0.4, 0.3], [0.2, 0.1]);
        assert!(new != old && (new.x - 0.2).abs() < 1e-6 && (new.y - 0.1).abs() < 1e-6 && (new.w - 0.2).abs() < 1e-6 && (new.h - 0.2).abs() < 1e-6);
    }

    #[test]
    fn a_game_is_opened_once_however_long_it_stays_open() {
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        let on = |names: &[&str]| names.iter().map(|n| (n.to_string(), format!("c:\\{n}.exe"))).collect::<Vec<_>>();
        let mut open = Vec::new();
        assert_eq!(just_opened(&mut open, &on(&["Hades"]), at(0)), [0]);
        // While it stays open nothing is said again, so another game chosen by hand stays chosen.
        for s in [1, 5, 600] {
            assert!(just_opened(&mut open, &on(&["Hades"]), at(s)).is_empty());
        }
        // A second game is opened beside it.
        assert_eq!(just_opened(&mut open, &on(&["Hades", "Rust"]), at(601)), [1]);
        // One look that misses a game does not count as closing it.
        assert!(just_opened(&mut open, &on(&["Rust"]), at(603)).is_empty());
        assert!(just_opened(&mut open, &on(&["Hades", "Rust"]), at(605)).is_empty());
        // Closed for a while and opened again is opened.
        assert!(just_opened(&mut open, &on(&["Rust"]), at(640)).is_empty());
        assert_eq!(just_opened(&mut open, &on(&["Hades", "Rust"]), at(700)), [0]);
    }

    #[test]
    fn the_page_goes_to_a_game_when_it_opens_and_never_takes_a_choice_back() {
        let start = Instant::now();
        let (mut games, mut d) = (Games::default(), DiscordCfg::default());
        let mut look = |games: &mut Games, secs: u64, names: &[&str]| {
            let now: Vec<_> = names.iter().map(|n| (n.to_string(), format!("d:\\riot games\\{n}\\{n}.exe"))).collect();
            games.notice(&mut d, &now, start + Duration::from_secs(secs));
            games.chosen.clone()
        };
        let on = |g: &str| Some(Some(g.to_string()));
        assert_eq!(look(&mut games, 0, &[]), None);
        assert_eq!(look(&mut games, 5, &["Hollow Deep"]), on("Hollow Deep"));
        // Another game's settings are chosen by hand while it is open: it stays on them.
        games.chosen = on("Rust");
        for secs in [6, 60, 3600] {
            assert_eq!(look(&mut games, secs, &["Hollow Deep"]), on("Rust"));
        }
        // So it does when those for while no game is open are chosen, and when the game closes.
        games.chosen = Some(None);
        assert_eq!(look(&mut games, 3601, &["Hollow Deep"]), Some(None));
        assert_eq!(look(&mut games, 3700, &[]), Some(None));
        // The next game opened is gone to again.
        assert_eq!(look(&mut games, 3800, &["Rocket League"]), on("Rocket League"));
        assert_eq!(d.seen.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["Rocket League", "Hollow Deep"]);
    }

    #[test]
    fn the_list_has_each_game_once_and_none_that_is_gone() {
        let mut d = DiscordCfg::default();
        d.saw("Hades", None, "D:/Epic Games/Hades/Hades.exe");
        d.saw("Old One", None, "D:/Epic Games/Old/old.exe");
        d.saw("rocket league", None, "D:/Epic Games/rocketleague/RocketLeague.exe");
        d.of_mut(None).only_in_game = false;
        d.of_mut(Some("Set By Hand")).show_time = false;
        let spot = crate::model::Area { x: 0.1, y: 0.1, w: 0.1, h: 0.1 };
        d.score_areas = vec![ScoreAreas { game: "Drawn".into(), mine: spot, ..Default::default() }, ScoreAreas { game: "Forgotten".into(), ..Default::default() }];
        let list = games_to_list(vec!["Rocket League".into(), "Rust".into()], &d, |path| !path.contains("old"));
        assert_eq!(list, ["Drawn", "Hades", "Rocket League", "Rust", "Set By Hand"]);
    }

    /// The words a part of the page shows.
    fn words(add: impl FnMut(&mut egui::Ui)) -> String {
        fn text(shape: &egui::Shape, to: &mut String) {
            match shape {
                egui::Shape::Text(t) => *to += &format!("{}\n", t.galley.text()),
                egui::Shape::Vec(all) => all.iter().for_each(|s| text(s, to)),
                _ => {}
            }
        }
        let (ctx, mut add, mut out) = (egui::Context::default(), add, String::new());
        crate::lang::set(crate::lang::Lang::English);
        apply(&ctx);
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 3000.0))), ..Default::default() };
        // The first frame only measures.
        for _ in 0..2 {
            let shown = ctx.run(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| add(ui));
            });
            out.clear();
            shown.shapes.iter().for_each(|s| text(&s.shape, &mut out));
        }
        out
    }

    #[test]
    fn a_game_that_gives_its_score_shows_nothing_of_the_picture() {
        let page = |game: &str, live: bool| words(|ui| game_rows(ui, &mut StatusCfg { live_score: live, ..Default::default() }, &mut Vec::new(), game, false, true));
        let of_the_screen = ["picture", "Read the score off the screen", "colour", "draw", "Watch the score"];
        for game in ["Rocket League", "Counter-Strike 2", "Dota 2", "League of Legends"] {
            for live in [false, true] {
                let text = page(game, live);
                assert!(text.contains("Take the score from the game"), "{game}: {text}");
                assert!(!of_the_screen.iter().any(|w| text.contains(w)), "{game}: {text}");
                // Only Rocket League sends its clock.
                assert_eq!(text.contains("Show the game's clock"), game == "Rocket League", "{game}");
                assert!(["Rocket League", "Counter-Strike 2", "Dota 2", "League of Legends"].iter().all(|g| *g == game || !text.contains(g)), "{game} speaks of another game: {text}");
            }
        }
        let text = page("Hades", false);
        assert!(of_the_screen[..4].iter().all(|w| text.contains(w)) && !text.contains("Take the score from the game"), "{text}");
    }

    #[test]
    fn siege_needs_a_picture_for_its_clock_alone() {
        let spot = crate::model::Area { x: 0.1, y: 0.1, w: 0.1, h: 0.1 };
        let siege = "Tom Clancy's Rainbow Six Siege";
        let drawn = || vec![ScoreAreas { game: siege.into(), mine: spot, theirs: spot, clock: spot, ..Default::default() }];
        let page = |clock: bool, mut areas: Vec<ScoreAreas>| words(|ui| game_rows(ui, &mut StatusCfg { show_game_clock: clock, ..Default::default() }, &mut areas, siege, false, true));
        let text = page(false, drawn());
        assert!(text.contains("Siege gives Padloom its score itself") && text.contains("Your team's colour") && text.contains("Show the game's clock"), "{text}");
        for of_the_picture in ["Take a picture", "off the screen", "Your saved places", "Watch the score"] {
            assert!(!text.contains(of_the_picture), "{of_the_picture}: {text}");
        }
        let text = page(true, drawn());
        assert!(text.contains("Take a picture") && text.contains("Read the clock off the screen") && text.contains("Your saved places") && text.contains("Game clock"), "{text}");
        for of_the_score in ["Read the score off the screen", "Your score", "Their score", "score boxes", "Watch the score"] {
            assert!(!text.contains(of_the_score), "{of_the_score}: {text}");
        }
        // Score boxes from before are no clock.
        assert!(!page(true, vec![ScoreAreas { game: siege.into(), mine: spot, theirs: spot, ..Default::default() }]).contains("Your saved places"));
    }

    #[test]
    fn an_example_shows_a_score_only_where_there_would_be_one() {
        let spot = crate::model::Area { x: 0.1, y: 0.1, w: 0.1, h: 0.1 };
        let mut d = DiscordCfg::default();
        d.of_mut(Some("Counter-Strike 2")).live_score = true;
        d.score_areas = vec![ScoreAreas { game: "Hades".into(), mine: spot, theirs: spot, clock: spot, ..Default::default() }];
        d.of_mut(Some("Hades")).show_game_clock = true;
        let line = |game: &str| example(&d, Some(game), "").unwrap().state;
        assert_eq!(line("Counter-Strike 2").as_deref(), Some("\u{1F7E6} CT 3 \u{2013} 1 T \u{1F7E7}"));
        assert_eq!(line("Hades").as_deref(), Some("Score: 3 \u{2013} 1 \u{00B7} 4:12"));
        assert_eq!(line("Rust"), None);
        // Siege's comes with every round it saves, with nothing drawn.
        assert_eq!(line("Tom Clancy's Rainbow Six Siege").as_deref(), Some("Score: 3 \u{2013} 1"));
        assert_eq!(example(&d, None, ""), None, "nothing shows outside games until that is asked for");
    }

    #[test]
    fn a_wait_reads_as_people_say_it_and_back() {
        crate::lang::set(crate::lang::Lang::English);
        assert_eq!(every_text(1.5), "1.5 s");
        assert_eq!(every_text(45.2), "45 s");
        assert_eq!(every_text(120.0), "2 min");
        assert_eq!(every_text(150.0), "2 min 30 s");
        for (typed, secs) in [("90", 90.0), ("45 s", 45.0), ("1,5", 1.5), ("2 min", 120.0), ("2:30", 150.0), ("2 min 30 s", 150.0)] {
            assert_eq!(every_secs(typed), Some(secs), "{typed}");
        }
        assert_eq!(every_secs("soon"), None);
    }
}
