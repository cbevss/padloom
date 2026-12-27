#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod lang;
mod account;
mod amgp;
mod battery;
mod bundle;
mod design;
mod board;
mod claims;
mod damage;
mod fights;
mod hitlog;
mod discord;
mod drivers;
mod emulation;
mod execution;
mod easy;
mod engine;
mod haptics;
mod hidhide;
mod hidpad;
mod icon;
mod kbm;
mod keyboards;
mod scripts;
mod health;
mod stream;
mod ds4win;
mod steamcfg;
mod operator_art;
mod keys;
mod lighting;
mod livescore;
mod avatars;
mod backup;
mod gallery;
mod games;
mod clips;
mod motion;
mod ranks;
mod toast;
mod tracker;
mod scoreboard;
mod screenscore;
mod siege;
mod mice;
mod mapping;
mod matches;
mod model;
mod mutelight;
mod osk;
mod output;
mod pack;
mod pictures;
mod platform;
mod presets;
mod recorder;
mod replay;
mod report;
mod storage;
mod switches;
mod tray;
mod ubisoft;
mod ui;
mod updater;

use engine::Shared;
use eframe::egui;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub const APP_NAME: &str = "Padloom";

/// Saves everything, stops the engine (which releases every held key) and exits.
/// Stops everything and exits without writing settings out: for right after a backup has been
/// restored, when what is in memory is the old state.
pub fn exit_without_saving(shared: &Shared) -> ! {
    output::cancel_all_and_wait(std::time::Duration::from_millis(300));
    shared.stop.store(true, Ordering::Relaxed);
    siege::presence::close();
    let t = Instant::now();
    while shared.status().running && t.elapsed() < Duration::from_millis(800) {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::process::exit(0)
}

pub fn shutdown_and_exit(shared: &Shared) -> ! {
    output::cancel_all_and_wait(std::time::Duration::from_millis(300));
    let profiles: Vec<_> = shared.profiles.lock().map(|m| m.values().cloned().collect()).unwrap_or_default();
    for p in profiles {
        let _ = storage::save_profile(&p);
    }
    let _ = storage::save_config(&shared.config());
    if let Ok(m) = shared.macros.lock() {
        let _ = storage::save_macros(&m);
    }
    shared.stop.store(true, Ordering::Relaxed);
    siege::presence::close();
    let t = Instant::now();
    while shared.status().running && t.elapsed() < Duration::from_millis(800) {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::process::exit(0);
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if let Some(i) = args.iter().position(|a| a == "--export-icon") {
        let path = args.get(i + 1).cloned().unwrap_or_else(|| "padloom.png".into());
        let size = 512;
        let img = ico::IconImage::from_rgba_data(size, size, icon::render(size));
        let f = std::fs::File::create(&path).expect("create png");
        img.write_png(f).expect("write png");
        return Ok(());
    }

    if let Some(i) = args.iter().position(|a| a == "--mute-light") {
        // Dev aid: --mute-light on|off sets the mute light of a DualSense on a cable.
        let on = args.get(i + 1).is_some_and(|a| a == "on");
        println!("mute light {}: {} controller(s) took it", if on { "on" } else { "off" }, mutelight::test_write(on));
        return Ok(());
    }

    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        // Dev aid: renders the UI off screen with the input engine disabled, saves a PNG, exits.
        let path = args.get(i + 1).cloned().unwrap_or_else(|| "padloom-ui.png".into());
        let view = args.get(i + 2).cloned().unwrap_or_else(|| "controller".into());
        let mut cfg = model::Config::default();
        cfg.overlay.kbm = view.starts_with("overlay-kbm");
        cfg.overlay.kbm_size = match view.as_str() { "overlay-kbm-small" => model::KbmSize::Small, "overlay-kbm-gaming" => model::KbmSize::Gaming, _ => model::KbmSize::Full };
        // PADLOOM_SNAPSHOT_SKIN=name: that built-in controller skin, switched on.
        if let Ok(skin) = std::env::var("PADLOOM_SNAPSHOT_SKIN") {
            cfg.design.skin = skin;
            cfg.design_on = true;
        }
        // PADLOOM_SNAPSHOT_DESIGN=file: a whole controller design from a JSON file, switched on.
        if let Some(d) = std::env::var("PADLOOM_SNAPSHOT_DESIGN").ok().and_then(|f| serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok()) {
            cfg.design = d;
            cfg.design_on = true;
        }
        // PADLOOM_SNAPSHOT_THEME=mode,accent[,glow], e.g. "Light,Green" or "Dark,Blue,White" (names as in Settings).
        if let Ok(t) = std::env::var("PADLOOM_SNAPSHOT_THEME") {
            let mut parts = t.split(',').map(str::trim);
            if let Some(m) = parts.next().and_then(|s| model::ThemeMode::ALL.into_iter().find(|m| m.label().eq_ignore_ascii_case(s))) {
                cfg.theme = m;
            }
            if let Some(a) = parts.next().and_then(|s| model::AccentColour::ALL.into_iter().find(|a| a.label().eq_ignore_ascii_case(s))) {
                cfg.accent = a;
            }
            if let Some(g) = parts.next().and_then(|s| model::InputGlow::all().into_iter().find(|g| g.label().eq_ignore_ascii_case(s))) {
                cfg.input_glow = g;
            }
        }
        let p = if let Some(file) = args.get(i + 3).filter(|a| !a.starts_with("--")) {
            let xml = std::fs::read_to_string(file).expect("read amgp");
            amgp::import(&xml, &amgp::profile_name_from_path(std::path::Path::new(file))).expect("import amgp").profile
        } else {
            model::Profile::desktop_preset()
        };
        cfg.active_profile = p.name.clone();
        cfg.last_edge = view.ends_with("-edge");
        cfg.last_kind = if view.ends_with("-ps4") {
            model::ControllerKind::PlayStation4
        } else if view.ends_with("-ps") || cfg.last_edge {
            model::ControllerKind::PlayStation
        } else if view.ends_with("-nin") {
            model::ControllerKind::Nintendo
        } else {
            model::ControllerKind::Xbox
        };
        let view = view.trim_end_matches("-edge").trim_end_matches("-ps4").trim_end_matches("-ps").trim_end_matches("-nin").to_string();
        let mut fps = model::Profile::default();
        fps.name = "Shooter".into();
        let demo = model::MacroDef { name: "Reload combo".into(), steps: vec![model::MacroStep::Tap { vk: 0x52 }, model::MacroStep::Wait { ms: 120 }, model::MacroStep::Down { vk: 0x10 }, model::MacroStep::Tap { vk: 0x31 }, model::MacroStep::Up { vk: 0x10 }, model::MacroStep::Text { text: "gg".into() }], repeat: 1, hotkey: Some(0x75) };
        let shared = Shared::new(vec![p, fps], cfg, vec![demo, model::MacroDef { name: "Spam jump".into(), steps: vec![model::MacroStep::Tap { vk: 0x20 }, model::MacroStep::Wait { ms: 60 }], repeat: 5, hotkey: None }]);
        // PADLOOM_SNAPSHOT_PRESS=1,2,100,x holds those keys and mouse buttons in the picture (hex codes;
        // 100 and 101 are scroll up and down; x is every button of the mouse's own, such as DPI).
        if let Ok(list) = std::env::var("PADLOOM_SNAPSHOT_PRESS") {
            if list.split(',').any(|k| k.trim() == "x") {
                mice::show_extras();
            }
            let keys: Vec<u16> = list.split(',').filter_map(|k| u16::from_str_radix(k.trim(), 16).ok()).collect();
            kbm::show_pressed(&keys);
        }
        if args.iter().any(|a| a == "--press") {
            // Simulated input: face-left button held, right trigger pulled, left stick tilted.
            // On the keyboard and mouse picture: both main mouse buttons, W and Space.
            kbm::show_pressed(&[0x01, 0x02, 0x57, 0x20]);
            let mut snap = mapping::PadSnapshot::default();
            snap.buttons[model::Btn::X.index()] = true;
            snap.triggers[1] = 0.8;
            snap.sticks[0] = [0.6, 0.35];
            if args.iter().any(|a| a == "--press-all") {
                // Every button except stick clicks, both triggers fully pulled, sticks centred.
                for b in model::Btn::ALL {
                    if !matches!(b, model::Btn::LStick | model::Btn::RStick) {
                        snap.buttons[b.index()] = true;
                    }
                }
                snap.triggers = [1.0, 1.0];
                snap.sticks[0] = [0.0, 0.0];
            }
            if args.iter().any(|a| a == "--press-home") {
                snap.buttons = Default::default();
                snap.buttons[model::Btn::Guide.index()] = true;
                snap.triggers = [0.0, 0.0];
                snap.sticks[0] = [0.0, 0.0];
            }
            if args.iter().any(|a| a == "--press-touchpad") {
                snap.buttons[model::Btn::Touchpad.index()] = true;
            }
            let kind = shared.config().last_kind;
            if let Ok(mut st) = shared.status.lock() {
                st.pads = vec![engine::PadStatus { name: "Test controller".into(), snap, set: 0, kind, edge: shared.config().last_edge, extra_pressed: Vec::new(), raw_pressed: Vec::new() }];
            }
        }
        let viewport = egui::ViewportBuilder::default()
            .with_title("Padloom snapshot")
            // PADLOOM_SNAPSHOT_HEIGHT makes the window taller, to capture long pages.
            .with_inner_size([std::env::var("PADLOOM_SNAPSHOT_WIDTH").ok().and_then(|v| v.parse().ok()).unwrap_or(1280.0), std::env::var("PADLOOM_SNAPSHOT_HEIGHT").ok().and_then(|v| v.parse().ok()).unwrap_or(800.0)])
            .with_clamp_size_to_monitor_size(false)
            .with_position([-6000.0, 100.0])
            .with_active(false);
        let options = eframe::NativeOptions { viewport, ..Default::default() };
        let job = ui::SnapshotJob::new(path.into(), &view);
        return eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(ui::Host::new(ui::App::new_snapshot(cc, shared, job))))));
    }

    // What the "not recognised" report would say, without opening the browser.
    if args.iter().any(|a| a == "--hardware-report") {
        let kind = if args.iter().any(|a| a == "mouse") { report::Kind::Mouse } else if args.iter().any(|a| a == "controller") { report::Kind::Controller } else { report::Kind::Keyboard };
        keyboards::start();
        mice::start();
        std::thread::sleep(std::time::Duration::from_secs(4));
        println!("{}", report::preview(kind));
        return Ok(());
    }

    // One battery reading, printed: what the Battery page would show. Asks only the brands
    // already allowed in Settings; add "listen" to ask nothing at all.
    if args.iter().any(|a| a == "--battery") {
        let cfg = storage::load_config().battery;
        let listen = cfg.listen_only || args.iter().any(|a| a == "listen");
        println!("{}", battery::report(listen, &cfg.allowed, cfg.low_at));
        return Ok(());
    }

    // Puts the game status on Discord for a few seconds and prints how Discord answered.
    if let Some(i) = args.iter().position(|a| a == "--read-cards") {
        // Dev aid: --read-cards <folder> reads the score boxes listed in the folder's list.txt
        // (picture name, then x y w h in dots for each of the two numbers) and lays what it
        // saw side by side in sheet.png there.
        if let Some(dir) = args.get(i + 1) {
            println!("{}", screenscore::read_cards(std::path::Path::new(dir)));
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--game-picture") {
        // Dev aid: saves the picture Padloom would take of the running game's own window.
        match (screenscore::game_picture(), args.get(i + 1)) {
            (Some(shot), Some(path)) => {
                let saved = image::RgbaImage::from_raw(shot.w as u32, shot.h as u32, shot.rgba).map(|img| img.save(path).is_ok());
                println!("{}x{} saved {:?}", shot.w, shot.h, saved);
            }
            _ => println!("no picture"),
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--read-score") {
        // Dev aid: what the screen reader makes of part of a picture: file, then x y w h as shares.
        let n = |k: usize, or: f32| args.get(i + 1 + k).and_then(|s| s.parse::<f32>().ok()).unwrap_or(or);
        let area = model::Area { x: n(1, 0.0), y: n(2, 0.0), w: n(3, 1.0), h: n(4, 1.0) };
        println!("{}", screenscore::describe(args.get(i + 1).map_or("", |s| s), area));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--read-board") {
        // Dev aid: the row of a scoreboard read in a picture file: --read-board FILE NAME.
        println!("{}", scoreboard::describe(args.get(i + 1).map_or("", |s| s), args.get(i + 2).map_or("", |s| s)));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--watch-board") {
        // Dev aid: reads your row of the scoreboard of the game in front: --watch-board SECONDS NAME.
        scoreboard::watch(args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(30), args.get(i + 2).map_or("", |s| s));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--rocket-card") {
        // Dev aid: draws the card, and the strip before it, for a recorded Rocket League match
        // (a message a line) as PNGs: --rocket-card FILE CARD.png STRIP.png. Without a file, the example.
        println!("{}", matches::draw(args.get(i + 1).map_or("", |s| s), args.get(i + 2).map_or("card.png", |s| s), args.get(i + 3).map_or("strip.png", |s| s)));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--gallery-seed") {
        // Dev aid: writes the gallery's first list, Padloom's own starter profiles.
        if let Some(path) = args.get(i + 1) {
            let _ = std::fs::write(path, gallery::seed(updater::current_version()));
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--games") {
        // Dev aid: lists the games found on this PC.
        for g in games::installed() {
            println!("{} | {} | {}", g.name, g.kind.label(), g.exe.as_deref().unwrap_or("-"));
        }
        // And the names the Discord page lists.
        println!("{}\nopen now: {:?}", games::names().join("\n"), platform::running_games().iter().map(|g| &g.0).collect::<Vec<_>>());
        return Ok(());
    }
    if args.iter().any(|a| a == "--motion-test") {
        // Dev aid: reads the controller's motion sensor for two seconds and says what it saw.
        let mut seen = 0;
        for _ in 0..20 {
            motion::want();
            std::thread::sleep(Duration::from_millis(100));
            if let Some(s) = motion::speed() {
                seen += 1;
                println!("speed {:+.2} {:+.2} {:+.2} deg/s", s[0], s[1], s[2]);
            }
        }
        println!("readings in {seen} of 20 looks");
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--watch-score") {
        // Dev aid: reads the score off the running game for some seconds with the boxes saved for
        // it, and says each change as it is seen: --watch-score SECONDS [live]. Only looks.
        let saved = std::env::var_os("APPDATA").and_then(|d| std::fs::read(std::path::Path::new(&d).join("Padloom").join("config.json")).ok());
        let cfg: model::Config = saved.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let game = platform::running_game().unwrap_or_default();
        let mut areas = model::ScoreAreas::for_game(&cfg.discord.score_areas, &game);
        if let Some(a) = &mut areas {
            a.live = args.iter().any(|a| a == "live");
        }
        println!("{game}: {} boxes set", if areas.is_some() { "has its" } else { "no" });
        let (began, mut was, mut in_front) = (Instant::now(), None, 0);
        while began.elapsed().as_secs_f32() < args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(20.0) {
            screenscore::sync(areas.clone());
            let now = (screenscore::current(), screenscore::current_place(), screenscore::current_clock().map(|c| c.text()));
            in_front += platform::foreground_is_game() as u32;
            if Some(&now) != was.as_ref() {
                println!("{:.1} s  {now:?}", began.elapsed().as_secs_f32());
                was = Some(now);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("the game was in front {in_front} times of {}", (began.elapsed().as_millis() / 100).max(1));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--watch-match") {
        // Dev aid: waits for the match being played to end, up to some seconds, and says what its
        // card would and when: --watch-match SECONDS [NAME]. Shows nothing on screen.
        let who = model::Player { username: args.get(i + 2).cloned().unwrap_or_default(), ..Default::default() };
        let (began, mut reader) = (Instant::now(), replay::Reader::default());
        while began.elapsed().as_secs() < args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(600) {
            if let Some(m) = replay::folder(true).and_then(|f| reader.look(&f, &who, |_| false)) {
                println!("{:?} {m:?}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()));
                break;
            }
            std::thread::sleep(Duration::from_millis(1000));
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--record-siege") {
        // Dev aid: copies what Siege writes during a round, until some rounds are saved:
        // --record-siege TO ROUNDS HOURS. Shows nothing on screen.
        let arg = |n: usize| args.get(i + n).and_then(|v| v.parse::<u64>().ok());
        let to = args.get(i + 1).map(std::path::PathBuf::from).unwrap_or_default();
        match replay::folder(false) {
            Some(saved) => println!("{:?}", replay::record(&saved.with_file_name("DissectTmp"), &saved, &to, arg(2).unwrap_or(3) as usize, arg(3).unwrap_or(12))),
            None => println!("no replays"),
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--replays") {
        // Dev aid: what Siege's replays say of matches: --replays FROM COUNT [NAME] [FOLDER].
        let arg = |n: usize| args.get(i + n).cloned().unwrap_or_default();
        let folder = if arg(4).is_empty() { replay::folder(false) } else { Some(arg(4).into()) };
        let who = model::Player { username: arg(3), ..Default::default() };
        if let Some(folder) = folder {
            replay::report(&folder, &who, arg(1).parse().unwrap_or(0), arg(2).parse().unwrap_or(3));
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--siege-rounds") {
        // Dev aid: every round as the scoreboard has it, a player to a line, from a folder of
        // logs or of matches' replays, to hold one against the other.
        board::list(std::path::Path::new(&args.get(i + 1).cloned().unwrap_or_default()));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--siege-arrange") {
        // Dev aid: draws the arranging of the panels: --siege-arrange OUT LOOK WIDE HIGH, see
        // `siege::editor::save`.
        lang::set(storage::load_config().language);
        let arg = |n: usize| args.get(i + n).cloned().unwrap_or_default();
        println!("{}", siege::editor::save(&arg(2), arg(3).parse().unwrap_or(1920), arg(4).parse().unwrap_or(1080), std::path::Path::new(&arg(1))));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--siege-board") {
        // Dev aid: draws the scoreboard of a match: --siege-board OUT FOLDER ROUND [LOOK [HEIGHT]],
        // see `board::try_out`.
        lang::set(storage::load_config().language);
        let arg = |n: usize| args.get(i + n).cloned().unwrap_or_default();
        println!("{}", board::try_out(std::path::Path::new(&arg(2)), &arg(3), &arg(4), arg(5).parse().unwrap_or(1080.0), std::path::Path::new(&arg(1))));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--damage-report") {
        // Dev aid: draws the damage report of a round: --damage-report OUT FOLDER ROUND [LOOK [SCALE]].
        lang::set(storage::load_config().language);
        // The folder is one of replays (a match's own) or of the logs `hitlog` reads; the round
        // counts from the last one, 0; for LOOK see `fights::save`. PADLOOM_NOTE_SHOW shows it too.
        let arg = |n: usize| args.get(i + n).cloned().unwrap_or_default();
        let folder = std::path::PathBuf::from(arg(2));
        let mut rounds = hitlog::all(&folder);
        if rounds.is_empty() {
            rounds = replay::damage_in(&folder);
        }
        let Some(picked) = rounds.len().checked_sub(1 + arg(3).parse::<usize>().unwrap_or(0)) else { return Ok(()) };
        // Only the rounds of the same match go together.
        let id = rounds[picked].id.clone();
        let picked = picked - rounds.iter().take(picked).filter(|r| r.id != id).count();
        rounds.retain(|r| r.id == id);
        println!("{:?}\n{}", rounds[picked], fights::save(rounds.clone(), picked, &arg(4), arg(5).parse().unwrap_or(1.0), std::path::Path::new(&arg(1))));
        // What everybody did in each round, to hold one source against the other.
        for r in &rounds {
            for (p, who) in r.players.iter().enumerate() {
                println!("sums {} {} {:?} {:?} {}", r.id, r.number, who.operator, { let t = r.tally(p); [t.dealt, t.taken, t.kills] }, who.you);
            }
        }
        if std::env::var("PADLOOM_NOTE_SHOW").is_ok() {
            // For real as well: the earlier rounds to look back at, and this one for so long.
            fights::set(true);
            let last = rounds.swap_remove(picked);
            rounds.into_iter().for_each(fights::keep);
            siege::keys::look(&siege::now(), true);
            siege::show::set_phase(siege::show::Phase::Between);
            fights::put(last);
            std::thread::sleep(std::time::Duration::from_secs(8));
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--match-card") {
        // Dev aid: draws the after-match card for the first match of a saved list to a PNG
        // (png, matches.json, config.json); with PADLOOM_NOTE_SHOW also shows it for real. With
        // PADLOOM_CARD_REPLAY set to a name it is that player's last match in Siege's replays,
        // and with PADLOOM_CARD_RANK the small card that follows with the rank points.
        let read = |n: usize| args.get(i + n).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        let (Some(list), config) = (read(2), read(3)) else { return Ok(()) };
        let played = std::env::var("PADLOOM_CARD_REPLAY").ok().and_then(|name| replay::Reader::default().newest(&replay::folder(false)?, &model::Player { username: name, ..Default::default() }));
        let card = match played {
            Some((m, _)) => tracker::played_card(&m, config.as_ref(), &serde_json::Value::Null),
            None if std::env::var("PADLOOM_CARD_RANK").is_ok() => tracker::rank_card(config.as_ref(), &list[0]).unwrap_or_default(),
            None => tracker::card_of(config.as_ref(), &list[0]),
        };
        let (w, h, mut dots) = toast::render_card(&card, 1.5);
        for d in dots.chunks_mut(4) {
            d.swap(0, 2);
        }
        if let (Some(path), Some(img)) = (args.get(i + 1), image::RgbaImage::from_raw(w as u32, h as u32, dots)) {
            let _ = img.save(path);
        }
        if std::env::var("PADLOOM_NOTE_SHOW").is_ok() {
            tracker::show_card(config.as_ref(), &list[0]);
            std::thread::sleep(Duration::from_secs(13));
        }
        return Ok(());
    }
    // The on-screen keyboard as a picture: --keyboard-picture FILE [shift] [xbox].
    if let Some(i) = args.iter().position(|a| a == "--keyboard-picture") {
        let has = |w: &str| args.iter().any(|a| a == w);
        lang::set(storage::load_config().language);
        let (w, h, mut dots) = osk::sample(has("shift"), if has("xbox") { model::ControllerKind::Xbox } else { model::ControllerKind::PlayStation });
        dots.chunks_exact_mut(4).for_each(|d| d.swap(0, 2));
        image::save_buffer(args.get(i + 1).expect("a file"), &dots, w as u32, h as u32, image::ColorType::Rgba8).expect("save the picture");
        return Ok(());
    }

    if let Some(i) = args.iter().position(|a| a == "--note-test") {
        // Dev aid: draws an on-screen note to a PNG; with PADLOOM_NOTE_SHOW also shows it for real.
        let text = args.get(i + 2).cloned().unwrap_or_else(|| "Clip saved".into());
        let (w, h, mut dots) = toast::render(&text, 1.5);
        for d in dots.chunks_mut(4) {
            d.swap(0, 2);
        }
        if let (Some(path), Some(img)) = (args.get(i + 1), image::RgbaImage::from_raw(w as u32, h as u32, dots)) {
            let _ = img.save(path);
        }
        if std::env::var("PADLOOM_NOTE_SHOW").is_ok() {
            toast::show(&text);
            std::thread::sleep(Duration::from_secs(4));
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--clip-run") {
        // Dev aid: runs the clip recorder as the app does for some seconds, saves a clip, and
        // says what the recorder reported along the way. Needs a game in front.
        let secs = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(10u64);
        let cfg = model::ClipsCfg { enabled: true, seconds: 15, beep: false, ..Default::default() };
        clips::sync(&cfg);
        for _ in 0..secs {
            std::thread::sleep(Duration::from_secs(1));
            let s = clips::state();
            println!("{:?} {:?} ready {:.1}s trouble {:?}", s.doing, s.game, s.ready, s.trouble);
        }
        clips::save();
        // One asked for as recording begins is saved once there are a few seconds of it.
        let asked = std::time::Instant::now();
        while clips::state().saved.is_none() && asked.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let s = clips::state();
        println!("saved after {:.1}s: {:?} trouble {:?}", asked.elapsed().as_secs_f32(), s.saved.map(|x| x.0), s.trouble);
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--clip-shrink") {
        // Dev aid: --clip-shrink <video> <out> <megabytes> makes a copy no bigger than that.
        let (Some(from), Some(out)) = (args.get(i + 1), args.get(i + 2)) else { return Ok(()) };
        let max = (args.get(i + 3).and_then(|m| m.parse::<f64>().ok()).unwrap_or(10.0) * 1_000_000.0) as u64;
        let _ = clips::video::start_media();
        let (from, out) = (std::path::Path::new(from), std::path::Path::new(out));
        let Ok(about) = clips::join::info(from) else { return Ok(()) };
        let edit = clips::edit::Edit::new(from.to_path_buf(), about.length, (about.w, about.h));
        let how = clips::save::How { side: 0, max_bytes: Some(max) };
        match clips::save::save(&edit, out, &how, &|_| {}, &std::sync::atomic::AtomicBool::new(false)) {
            Ok(size) => println!("{size:?} bytes; was {about:?}, now {:?}", clips::join::info(out).ok()),
            Err(e) => println!("failed: {}", e.message()),
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--clip-dump") {
        let _ = clips::video::start_media();
        println!("{}", args.get(i + 1).map_or(String::new(), |p| clips::join::dump(std::path::Path::new(p)).unwrap_or_else(|e| e.message())));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--play-test") {
        // Dev aid: opens a clip in the player with its sound off, moves about in it, and cuts a
        // stretch out of it to the exact picture. Says what came of each.
        let Some(path) = args.get(i + 1).map(std::path::PathBuf::from) else { return Ok(()) };
        let _ = clips::video::start_media();
        let about = clips::join::info(&path);
        let Ok(about) = about else { return Ok(()) };
        let mut edit = clips::edit::Edit::new(path.clone(), about.length, (about.w, about.h));
        // The middle third taken out, to hear and see how the player gets over a cut.
        let third = about.length / 3;
        edit.split(clips::edit::Spot { clip: 0, at: third });
        edit.split(clips::edit::Spot { clip: 0, at: 2 * third });
        edit.set_keep(0, 1, false);
        let p = clips::play::Player::open(edit.clone(), 0, || {});
        let t = Instant::now();
        while p.take_frame().is_none() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(2));
        }
        println!("{about:?}: first picture in {:?} {:?}", t.elapsed(), p.trouble());
        p.play();
        let t = Instant::now();
        let (mut shown, mut last, mut longest, mut times) = (0, Instant::now(), Duration::ZERO, Vec::new());
        while !p.playing() && t.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let began = Instant::now();
        while p.playing() && began.elapsed() < Duration::from_secs(20) {
            if p.take_frame().is_some() {
                shown += 1;
                if shown > 1 {
                    longest = longest.max(last.elapsed());
                    if last.elapsed() > Duration::from_millis(30) {
                        times.push((clips::play::clock(p.spot().at), last.elapsed().as_millis()));
                    }
                }
                last = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        println!("played {} in {:?}: {shown} pictures, {:.1} a second, the longest wait {longest:?}, waits over 30 ms {times:?}", clips::play::clock(edit.length()), began.elapsed(), shown as f32 / began.elapsed().as_secs_f32());
        // Saving the same edit, and how long that takes.
        let out = path.with_file_name("play-test-saved.mp4");
        let t = Instant::now();
        let made = clips::save::save(&edit, &out, &clips::save::How::default(), &|_| {}, &std::sync::atomic::AtomicBool::new(false));
        println!("saved {made:?} in {:?}: {:?}", t.elapsed(), clips::join::info(&out));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--clip-test") {
        // Dev aid: records the screen for some seconds into a file and says how it went.
        let secs = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(4.0);
        println!("{}", clips::test_record(secs, std::path::Path::new(args.get(i + 2).map_or("clip-test.mp4", |s| s))));
        return Ok(());
    }
    if args.iter().any(|a| a == "--live-score-paths") {
        // Dev aid: where each game's settings file would go. Writes nothing.
        println!("{}", livescore::describe());
        return Ok(());
    }
    if args.iter().any(|a| a == "--discord-test") {
        println!("{}", discord::test_run(10));
        return Ok(());
    }

    if args.iter().any(|a| a == "--check-update") {
        match updater::check() {
            Ok(Some(i)) => println!("update available: {} (current {})", i.version, updater::current_version()),
            Ok(None) => println!("up to date ({})", updater::current_version()),
            Err(e) => {
                println!("error: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--update-now") {
        // Headless update for testing and scripting; --no-relaunch leaves the new exe stopped.
        let code = match updater::check() {
            Ok(Some(info)) => match updater::install(&info) {
                Ok(exe) => {
                    println!("updated to {}", info.version);
                    if !args.iter().any(|a| a == "--no-relaunch") {
                        let _ = updater::relaunch(&exe);
                    }
                    0
                }
                Err(e) => {
                    println!("error: {e}");
                    1
                }
            },
            Ok(None) => {
                println!("up to date ({})", updater::current_version());
                0
            }
            Err(e) => {
                println!("error: {e}");
                1
            }
        };
        std::process::exit(code);
    }

    if let Some(i) = args.iter().position(|a| a == "--battery-dock") {
        let parent = args.get(i + 1).and_then(|p| p.parse::<u32>().ok());
        return ui::run_battery_dock(parent);
    }

    if let Some(i) = args.iter().position(|a| a == "--overlay") {
        let parent = args.get(i + 1).and_then(|p| p.parse::<u32>().ok());
        return ui::run_overlay(parent);
    }

    if args.iter().any(|a| a == "--uninstall") {
        std::process::exit(platform::uninstall(args.iter().any(|a| a == "--quiet")));
    }

    if let Some(pid) = args.iter().position(|a| a == "--wait-pid").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<u32>().ok()) {
        platform::wait_for_pid(pid, 10_000);
    }
    updater::cleanup_old();

    // Double-clicked .padloom file: hand it to the running copy (or this one) through a drop file.
    let importing = args.iter().position(|a| a == "--import").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
    if let Some(path) = &importing {
        let _ = std::fs::create_dir_all(storage::root());
        let _ = std::fs::write(storage::pending_import_path(), path.to_string_lossy().as_bytes());
    }

    let Some(_instance) = platform::SingleInstance::acquire() else {
        platform::show_window(platform::find_main_window());
        return Ok(());
    };

    let mut config = storage::load_config();
    lang::set(config.language);
    let mut profiles = storage::load_profiles();
    if profiles.is_empty() {
        let p = model::Profile::default();
        let _ = storage::save_profile(&p);
        profiles.push(p);
    }
    if !profiles.iter().any(|p| p.name == config.active_profile) {
        config.active_profile = profiles[0].name.clone();
    }
    // --minimized (used by the sign-in entry) hides this launch only; it must not change the saved setting.
    let start_hidden = importing.is_none() && (config.start_minimized || args.iter().any(|a| a == "--minimized"));
    if config.launch_at_startup {
        // Keep the sign-in entry pointing at this exe (it moves when an installer replaces an old download).
        let _ = platform::set_launch_at_startup(true);
    }
    let shared = Shared::new(profiles, config, storage::load_macros());
    let _engine = engine::spawn(shared.clone());
    {
        let s = shared.clone();
        platform::listen_for_quit(move || shutdown_and_exit(&s));
    }
    platform::refresh_installed_version(updater::current_version());
    platform::register_file_type();
    pictures::log(&format!("Padloom {} started; data folder {}", updater::current_version(), storage::root().display()));

    let icon_size = 64;
    let viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_decorations(false)
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([900.0, 580.0])
        .with_icon(egui::IconData { rgba: icon::render(icon_size), width: icon_size, height: icon_size });
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };

    eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(ui::Host::new(ui::App::new(cc, shared, start_hidden))))))
}
