//! Every feature the Emulation page lists is exercised here by a Luau script run in a test
//! session: virtual clock, fake keys, nothing sent to Windows.
use super::*;

fn run_all(scripts: &[EmuScript], max_time: f64) -> Vec<LogLine> {
    let session = Session::new();
    let opt = Options { test: true, end_when_idle: true, timeout: Duration::from_secs(10), max_time };
    run_session(&session, scripts, opt);
    let log = lock(&session.log).clone();
    log
}

fn script(kind: ScriptKind, name: &str, code: &str) -> EmuScript {
    EmuScript { name: name.into(), kind, code: code.into(), enabled: true }
}

fn text(log: &[LogLine]) -> String {
    log.iter().map(|l| format!("[{:?}] {}", l.level, l.text)).collect::<Vec<_>>().join("\n")
}

/// Runs scripts that must finish by printing PASS with nothing logged as an error.
fn pass_all(scripts: &[EmuScript]) -> Vec<LogLine> {
    let log = run_all(scripts, 60.0);
    let out = text(&log);
    assert!(!log.iter().any(|l| l.level == Level::Error), "script error:\n{out}");
    assert!(log.iter().any(|l| l.text == "PASS"), "script did not reach PASS:\n{out}");
    log
}

fn pass(code: &str) -> Vec<LogLine> {
    pass_all(&[script(ScriptKind::Script, "Test", code)])
}

fn pass_client(code: &str) -> Vec<LogLine> {
    pass_all(&[script(ScriptKind::LocalScript, "Test", code)])
}

#[test]
fn boots() {
    pass("print(game:GetService('Players').Name) print('PASS')");
}

const PRELUDE: &str = "local function eq(a, b, what) if a ~= b then error((what or \"eq\") .. \": expected \" .. tostring(b) .. \", got \" .. tostring(a), 2) end end local function near(a, b, eps, what) if math.abs(a - b) > (eps or 1e-4) then error((what or \"near\") .. \": expected \" .. tostring(b) .. \", got \" .. tostring(a), 2) end end local function fails(f, pattern) local ok, err = pcall(f) if ok then error(\"expected an error\", 2) end if pattern and not string.find(tostring(err), pattern, 1, true) then error(\"wrong error: \" .. tostring(err), 2) end end ";

/// A test script with `eq`, `near` and `fails` in front of it (on line 1, so line numbers hold).
fn with_prelude(code: &str) -> String {
    format!("{PRELUDE}{code}")
}

#[test]
fn language_features() {
    let log = pass(&with_prelude(include_str!("tests/lang.luau")));
    assert!(log.iter().any(|l| l.level == Level::Warn && l.text == "a warning 1"));
}

#[test]
fn standard_libraries() {
    pass(&with_prelude(include_str!("tests/stdlib.luau")));
}

#[test]
fn task_scheduling_and_signals() {
    let log = run_all(&[script(ScriptKind::Script, "Test", &with_prelude(include_str!("tests/tasks.luau")))], 60.0);
    let out = text(&log);
    assert!(log.iter().any(|l| l.text == "PASS"), "{out}");
    let errors: Vec<_> = log.iter().filter(|l| l.level == Level::Error).collect();
    assert_eq!(errors.len(), 1, "{out}");
    assert!(errors[0].text.contains("handler failed on purpose") && errors[0].text.contains("ServerScriptService.Test:"), "{out}");
}

#[test]
fn data_types() {
    pass(&with_prelude(include_str!("tests/types.luau")));
}

#[test]
fn instances_methods_events_and_parts() {
    pass(&with_prelude(include_str!("tests/instances.luau")));
}

#[test]
fn services() {
    let log = pass(&with_prelude(include_str!("tests/services.luau")));
    let out = text(&log);
    assert!(out.contains("[Notification] Hello: from a test"), "{out}");
    assert!(out.contains("[Info] closing"), "BindToClose did not run:\n{out}");
}

#[test]
fn player_character_humanoid_and_physics() {
    pass(&with_prelude(include_str!("tests/character.luau")));
}

#[test]
fn client_input_gui_camera_tools_prompts_chat() {
    let log = pass_client(&with_prelude(include_str!("tests/client.luau")));
    let out = text(&log);
    assert!(out.contains("[Chat] Player1: hello there") && out.contains("[Chat] Server restarting"), "{out}");
}

#[test]
fn remotes_bindables_and_modules() {
    let log = run_all(
        &[
            script(ScriptKind::Script, "Server", &with_prelude(include_str!("tests/remote_server.luau"))),
            script(ScriptKind::LocalScript, "Client", &with_prelude(include_str!("tests/remote_client.luau"))),
            script(ScriptKind::ModuleScript, "Shared", include_str!("tests/remote_module.luau")),
            script(ScriptKind::ModuleScript, "Empty", "local unused = 1"),
            script(ScriptKind::ModuleScript, "Broken", "error('module failed')"),
            script(ScriptKind::ModuleScript, "Unused", "error('a module nobody requires never runs')"),
        ],
        60.0,
    );
    let out = text(&log);
    assert!(out.contains("SERVER OK") && log.iter().any(|l| l.text == "PASS"), "{out}");
    // The only error logged is the one the broken module raised when it was required.
    let errors: Vec<_> = log.iter().filter(|l| l.level == Level::Error).collect();
    assert_eq!(errors.len(), 1, "{out}");
    assert!(errors[0].text.contains("ReplicatedStorage.Broken:1: module failed"), "{out}");
}

#[test]
fn data_stores_persist_between_sessions() {
    *lock(&TEST_STORE) = String::new();
    let code = with_prelude(include_str!("tests/datastore.luau"));
    assert!(text(&pass(&code)).contains("runs=1"));
    assert!(text(&pass(&code)).contains("runs=2"));
    assert!(lock(&TEST_STORE).contains("\"sword\""));
}

#[test]
fn scripts_start_stop_and_are_sandboxed() {
    let worker = "workspace:WaitForChild('Starts').Value += 1\n\
        game:GetService('RunService').Heartbeat:Connect(function() workspace.Beats.Value += 1 end)\n\
        while true do task.wait(0.05) workspace.Ticks.Value += 1 end";
    let mut off = script(ScriptKind::Script, "Off", "error('a script that is switched off in the list never runs')");
    off.enabled = false;
    pass_all(&[
        script(ScriptKind::Script, "Boss", &with_prelude(include_str!("tests/lifecycle.luau"))),
        script(ScriptKind::Script, "Worker", worker),
        script(ScriptKind::Script, "Sleeper", "task.wait(3) Instance.new('Folder', workspace).Name = 'Woke'"),
        off,
    ]);
}

#[test]
fn syntax_and_runtime_errors_are_clear() {
    let log = run_all(
        &[
            script(ScriptKind::Script, "Bad", "local x = 1\nlocal y = = 2"),
            script(ScriptKind::Script, "Crash", "local function inner()\n    local t = nil\n    return t.field\nend\nlocal function outer() return inner() + 1 end\nouter()"),
            script(ScriptKind::LocalScript, "Late", "task.wait(0.1)\nworkspace.Nope.Name = 'x'"),
            script(ScriptKind::Script, "Good", "task.wait(0.2) print('PASS')"),
        ],
        30.0,
    );
    let out = text(&log);
    let errors: Vec<&str> = log.iter().filter(|l| l.level == Level::Error).map(|l| l.text.as_str()).collect();
    assert_eq!(errors.len(), 3, "{out}");
    assert!(errors[0].starts_with("ServerScriptService.Bad:2: "), "{out}");
    assert!(errors[1].starts_with("ServerScriptService.Crash:3: attempt to index nil with 'field'"), "{out}");
    assert!(errors[1].contains("  at ServerScriptService.Crash:3 function inner") && errors[1].contains("  at ServerScriptService.Crash:5 function outer") && errors[1].contains("  at ServerScriptService.Crash:6"), "{out}");
    assert!(!errors[1].contains("padloom/"), "library frames leak into the trace:\n{out}");
    assert!(errors[2].starts_with("Players.Player1.PlayerScripts.Late:2: Nope is not a valid member of Workspace \"Workspace\""), "{out}");
    assert!(log.iter().any(|l| l.text == "PASS"), "one script failing must not stop the others:\n{out}");

    assert_eq!(check("print('fine')\nlocal t: {number} = {}"), None);
    let (line, message) = check("local a = 1\nlocal b = = 2").expect("a syntax error");
    assert_eq!(line, 2);
    assert!(message.contains("Expected identifier") || message.contains("xpected"), "{message}");
}

#[test]
fn infinite_loops_are_ended_by_the_watchdog() {
    let session = Session::new();
    let opt = Options { test: true, end_when_idle: true, timeout: Duration::from_millis(300), max_time: 30.0 };
    let scripts = [
        script(ScriptKind::Script, "Spinner", "while true do end"),
        script(ScriptKind::Script, "Handler", "game:GetService('RunService').Heartbeat:Once(function() while true do end end)"),
        script(ScriptKind::Script, "Good", "task.wait(0.2) print('PASS')"),
    ];
    let began = Instant::now();
    run_session(&session, &scripts, opt);
    let log = lock(&session.log).clone();
    let out = text(&log);
    assert_eq!(log.iter().filter(|l| l.level == Level::Error && l.text.contains("Script timeout: exhausted allowed execution time")).count(), 2, "{out}");
    assert!(log.iter().any(|l| l.text.contains("ServerScriptService.Spinner:1")), "{out}");
    assert!(log.iter().any(|l| l.text == "PASS"), "{out}");
    assert!(began.elapsed() < Duration::from_secs(5));
}

fn background(scripts: Vec<EmuScript>, commands: &[&str]) -> (Arc<Session>, std::thread::JoinHandle<()>) {
    let session = Session::new();
    lock(&session.commands).extend(commands.iter().map(|c| c.to_string()));
    let s = session.clone();
    let opt = Options { test: true, end_when_idle: false, timeout: Duration::from_secs(10), max_time: f64::INFINITY };
    let handle = std::thread::spawn(move || run_session(&s, &scripts, opt));
    (session, handle)
}

fn wait_done(session: &Session) -> bool {
    let began = Instant::now();
    while !session.done.load(Ordering::Relaxed) && began.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    session.done.load(Ordering::Relaxed)
}

#[test]
fn stop_ends_waiting_and_spinning_scripts() {
    for code in ["while true do task.wait() end", "task.wait(0.1) while true do end", "game:BindToClose(function() while true do task.wait() end end) task.wait(1e9)"] {
        let (session, handle) = background(vec![script(ScriptKind::Script, "Loop", code)], &[]);
        std::thread::sleep(Duration::from_millis(150));
        assert!(!session.done.load(Ordering::Relaxed));
        session.stop.store(true, Ordering::Relaxed);
        assert!(wait_done(&session), "stop did not end: {code}");
        handle.join().unwrap();
        assert!(!lock(&session.log).iter().any(|l| l.level == Level::Error), "{}", text(&lock(&session.log)));
    }
}

#[test]
fn pause_holds_scripts_and_resume_continues() {
    let (session, handle) = background(vec![script(ScriptKind::Script, "Clock", "local n = 0 while true do task.wait(0.05) n += 1 print(n) end")], &[]);
    let count = || lock(&session.log).len();
    // Waits on what the script prints, not on a fixed time, so a busy machine cannot fail it.
    let reaches = |n: usize| {
        let began = Instant::now();
        while count() < n && began.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        count() >= n
    };
    assert!(reaches(2), "the script never started");
    session.paused.store(true, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(100));
    let held = count();
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(count(), held, "scripts ran while paused");
    session.paused.store(false, Ordering::Relaxed);
    assert!(reaches(held + 2), "scripts did not continue after resume");
    session.stop.store(true, Ordering::Relaxed);
    assert!(wait_done(&session));
    handle.join().unwrap();
}

#[test]
fn command_bar_explorer_properties_and_preview() {
    watch();
    let commands = ["workspace.Baseplate.Size", "Instance.new('Part', workspace).Name = 'FromCommand'", "this is not luau", "error('command failed')", "game.Players.LocalPlayer.Name"];
    let gui = "local gui = Instance.new('ScreenGui', game.Players.LocalPlayer.PlayerGui) local label = Instance.new('TextLabel', gui) label.Size = UDim2.fromOffset(100, 30) label.Text = 'Hello HUD'";
    let (session, handle) = background(vec![script(ScriptKind::LocalScript, "Hud", gui)], &commands);
    session.inspect.store(2, Ordering::Relaxed);
    let began = Instant::now();
    while lock(&session.explorer).is_empty() && began.elapsed() < Duration::from_secs(5) {
        watch();
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(100));
    session.stop.store(true, Ordering::Relaxed);
    assert!(wait_done(&session));
    handle.join().unwrap();
    let out = text(&lock(&session.log));
    assert!(out.contains("[Info] > workspace.Baseplate.Size\n[Info] 512, 20, 512"), "{out}");
    assert!(out.contains("[Error] Command:1:") && out.contains("command failed") && out.contains("[Info] Player1"), "{out}");
    let explorer = lock(&session.explorer).clone();
    assert!(explorer.starts_with("0\t2\tWorkspace\tWorkspace\n"), "{explorer}");
    for needle in ["\tPart\tBaseplate", "\tPart\tFromCommand", "\tPlayer\tPlayer1", "\tHumanoid\tHumanoid", "\tLocalScript\tHud", "\tTextLabel\tTextLabel"] {
        assert!(explorer.contains(needle), "{needle} missing from:\n{explorer}");
    }
    let properties = lock(&session.properties).clone();
    assert!(properties.starts_with("ClassName\tWorkspace\n") && properties.contains("Gravity\t196.2") && properties.contains("CurrentCamera\tWorkspace.Camera"), "{properties}");
    assert!(lock(&session.stats).contains("Scripts running\t1"), "{}", lock(&session.stats));
    let frame = lock(&session.frame).clone();
    assert_eq!(frame.size, [800.0, 600.0]);
    assert!(frame.draws.iter().filter(|d| matches!(d, Draw::Poly { .. })).count() > 10, "the preview has the world in it");
    assert!(frame.draws.iter().any(|d| matches!(d, Draw::Text { text, .. } if text == "Hello HUD")));
}

#[test]
fn api_lists_only_what_is_emulated() {
    let api = api();
    let has = |list: &str, name: &str| api.lists.get(list).is_some_and(|l| l.iter().any(|n| n == name));
    for service in ["Players", "Workspace", "ReplicatedStorage", "ServerStorage", "ServerScriptService", "RunService", "UserInputService", "TweenService", "Lighting", "SoundService", "HttpService", "DataStoreService", "MemoryStoreService", "TeleportService", "MarketplaceService", "CollectionService", "PathfindingService", "PhysicsService", "ContextActionService", "ProximityPromptService", "StarterGui", "TextChatService", "Teams", "Debris", "GuiService", "StarterPlayer", "ReplicatedFirst", "ContentProvider", "LocalizationService", "TextService", "HapticService"] {
        assert!(has("services", service), "{service}");
    }
    assert!(!has("services", "AnimationService") && !has("services", "DataModel"));
    for ty in ["Instance", "Vector2", "Vector3", "Vector2int16", "Vector3int16", "CFrame", "Color3", "BrickColor", "UDim", "UDim2", "Rect", "Region3", "Ray", "RaycastParams", "OverlapParams", "TweenInfo", "NumberRange", "NumberSequence", "NumberSequenceKeypoint", "ColorSequence", "ColorSequenceKeypoint", "PhysicalProperties", "Random", "DateTime", "Font", "Axes", "Faces"] {
        assert!(has("types", ty), "{ty}");
    }
    for global in ["print", "warn", "error", "assert", "require", "pairs", "ipairs", "next", "pcall", "xpcall", "type", "typeof", "tonumber", "tostring", "select", "unpack", "rawget", "rawset", "rawequal", "rawlen", "getmetatable", "setmetatable", "task", "game", "workspace", "script", "Enum", "math", "string", "table", "coroutine", "utf8", "os", "bit32", "buffer", "debug"] {
        assert!(has("globals", global), "{global}");
    }
    for class in ["Part", "Model", "Folder", "RemoteEvent", "RemoteFunction", "UnreliableRemoteEvent", "BindableEvent", "BindableFunction", "Script", "LocalScript", "ModuleScript", "ScreenGui", "TextButton", "Humanoid"] {
        assert!(has("classes", class), "{class}");
    }
    let member = |of: &str, name: &str| api.members.get(of).is_some_and(|l| l.iter().any(|n| n == name));
    assert!(member("Part", "Position") && member("Part", "Touched") && member("Part", "GetChildren") && member("Humanoid", "TakeDamage"));
    assert!(member("task", "wait") && member("Vector3", "new") && member("Enum.KeyCode", "Space") && member("RemoteEvent", "FireServer"));
    assert!(api.all_members.iter().any(|m| m == "WaitForChild"));
}

#[test]
fn json_and_preview_frames() {
    let lua = Lua::new();
    let t: Value = lua.load("return { a = { 1, 2 }, b = 'x', c = 1.5, d = true }").eval().unwrap();
    let json = to_json(&t, 0).unwrap();
    assert_eq!(json["a"][1], 2);
    assert_eq!(json["c"], 1.5);
    let back = from_json(&lua, &json).unwrap();
    assert_eq!(back.as_table().unwrap().get::<String>("b").unwrap(), "x");
    let cyclic: Value = lua.load("local t = {} t.t = t return t").eval().unwrap();
    assert!(to_json(&cyclic, 0).is_err());
    let frame = parse_frame(10.0, 10.0, &[0.0, 3.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 5.0, 0.0, 5.0, 5.0, 1.0, 2.0, 3.0, 14.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0], &["hi".into()]);
    assert_eq!(frame.draws.len(), 2);
    assert!(matches!(&frame.draws[0], Draw::Poly { points, color } if points.len() == 3 && *color == [255, 0, 0, 255]));
    assert!(matches!(&frame.draws[1], Draw::Text { text, align: 1, .. } if text == "hi"));
}
