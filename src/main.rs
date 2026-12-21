#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod amgp;
mod battery;
mod bundle;
mod design;
mod discord;
mod drivers;
mod emulation;
mod execution;
mod engine;
mod haptics;
mod hidhide;
mod hidpad;
mod icon;
mod kbm;
mod keyboards;
mod scripts;
mod keys;
mod lighting;
mod mice;
mod mapping;
mod model;
mod mutelight;
mod output;
mod pictures;
mod platform;
mod presets;
mod recorder;
mod report;
mod storage;
mod switches;
mod tray;
mod ui;
mod updater;

use engine::Shared;
use eframe::egui;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub const APP_NAME: &str = "Padloom";

/// Saves everything, stops the engine (which releases every held key) and exits.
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
        // PADLOOM_SNAPSHOT_PLAIN_MOUSE draws the mouse without its design.
        cfg.mouse_design = std::env::var("PADLOOM_SNAPSHOT_PLAIN_MOUSE").is_err();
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
            .with_inner_size([1280.0, std::env::var("PADLOOM_SNAPSHOT_HEIGHT").ok().and_then(|v| v.parse().ok()).unwrap_or(800.0)])
            .with_position([-6000.0, 100.0])
            .with_active(false);
        let options = eframe::NativeOptions { viewport, ..Default::default() };
        let job = ui::SnapshotJob::new(path.into(), &view);
        return eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(ui::App::new_snapshot(cc, shared, job)))));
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

    // Dev/setup helper: --import-picture <model-slug> <image> [marks.json with {"Button(A)": [x, y, r], ...} in image pixels]
    if let Some(i) = args.iter().position(|a| a == "--import-picture") {
        let code = match import_picture_cli(args.get(i + 1).map(String::as_str), args.get(i + 2).map(String::as_str), args.get(i + 3).map(String::as_str)) {
            Ok(msg) => {
                println!("{msg}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
        std::process::exit(code);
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
    {
        let p = pictures::try_load();
        pictures::log(&format!(
            "Padloom {} started; data folder {}; pictures: {}",
            updater::current_version(),
            storage::root().display(),
            match &p {
                Ok(p) => format!("{} set ({})", p.models.len(), p.models.keys().map(|m| m.slug()).collect::<Vec<_>>().join(", ")),
                Err(e) => format!("error: {e}"),
            }
        ));
    }

    let icon_size = 64;
    let viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_decorations(false)
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([1040.0, 640.0])
        .with_icon(egui::IconData { rgba: icon::render(icon_size), width: icon_size, height: icon_size });
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };

    eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, shared, start_hidden)))))
}

fn import_picture_cli(slug: Option<&str>, image: Option<&str>, marks: Option<&str>) -> Result<String, String> {
    use pictures::{Mark, PictureModel};
    let slug = slug.ok_or("usage: --import-picture <model> <image> [marks.json]")?;
    let model = PictureModel::ALL.into_iter().find(|m| m.slug() == slug).ok_or_else(|| format!("unknown model {slug}; use one of dualsense, dualsense-edge, dualshock4, xbox, switch-pro, 8bitdo-ultimate-2c, gamesir-cyclone-2"))?;
    let bytes = std::fs::read(image.ok_or("missing image path")?).map_err(|e| e.to_string())?;
    let im = pictures::process(&bytes)?;
    let mut all = pictures::load();
    pictures::store(&mut all, model, &im, false)?;
    let mut n = 0;
    if let Some(path) = marks {
        let raw: std::collections::BTreeMap<String, serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let (w, h) = im.original.dimensions();
        let (w, h) = (w as f32, h as f32);
        let entry = all.models.get_mut(&model).ok_or("picture missing after store")?;
        for (k, v) in raw {
            let mark = if let Some(poly) = v.get("poly").and_then(|p| p.as_array()) {
                let pts: Vec<[f32; 2]> = poly.iter().filter_map(|q| Some([q.get(0)?.as_f64()? as f32 / w, q.get(1)?.as_f64()? as f32 / h])).collect();
                let cx = pts.iter().map(|p| p[0]).sum::<f32>() / pts.len().max(1) as f32;
                let cy = pts.iter().map(|p| p[1]).sum::<f32>() / pts.len().max(1) as f32;
                Mark { x: cx, y: cy, r: 0.03, poly: Some(pts) }
            } else {
                let a: Vec<f32> = v.as_array().map(|a| a.iter().filter_map(|x| x.as_f64().map(|x| x as f32)).collect()).unwrap_or_default();
                let [x, y, r] = a[..] else { return Err(format!("bad mark for {k}")) };
                Mark { x: x / w, y: y / h, r: r / w, poly: None }
            };
            entry.marks.insert(k, mark);
            n += 1;
        }
        entry.version += 1;
        pictures::save(&all)?;
    }
    Ok(format!(
        "{} picture saved ({}x{}, original kept {}, overlay cut-out {}), {n} button spots",
        model.label(),
        im.original.width(),
        im.original.height(),
        if im.raw.is_some() { "byte for byte" } else { "resized" },
        if im.cutout.is_some() { "made" } else { "not needed" }
    ))
}
