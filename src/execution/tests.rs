//! Every runtime and adapter is run for real here: Luau in Padloom's engine, Python, Node.js and
//! PowerShell as child processes (each skipped with a note when it is not installed on the
//! machine running the tests), RCON against a local server that speaks the protocol, and the
//! Roblox Open Cloud flow against a local HTTP server that answers like the API does.

use super::adapters::{self, Link};
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

fn script(name: &str, language: &str, target: &str, code: &str) -> ExecScript {
    ExecScript { name: name.into(), language: language.into(), target: target.into(), kind: ScriptKind::Script, code: code.into(), enabled: true }
}

fn allow_all() -> Settings {
    let mut s = Settings::default();
    for l in languages() {
        s.permissions.insert(format!("run:{}", l.id));
    }
    for a in adapters::adapters() {
        s.permissions.insert(format!("connect:{}", a.id));
    }
    s
}

fn finish(run: &Run, seconds: u64) -> (Outcome, String) {
    let began = Instant::now();
    loop {
        if let Some((_, outcome, detail)) = run.job.ended() {
            return (outcome, detail);
        }
        assert!(began.elapsed() < Duration::from_secs(seconds), "{} did not end:\n{}", run.title, text(run));
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn text(run: &Run) -> String {
    run.job.log(0).0.iter().map(|l| format!("[{:?}] {}", l.level, l.text)).collect::<Vec<_>>().join("\n")
}

fn wait_for(run: &Run, needle: &str) {
    let began = Instant::now();
    while !text(run).contains(needle) {
        assert!(began.elapsed() < Duration::from_secs(20), "never printed {needle:?}:\n{}", text(run));
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Runs a standalone script to its end and returns how it ended and what it printed.
fn standalone(name: &str, language: &str, code: &str, settings: &Settings) -> (Outcome, String, String) {
    let s = script(name, language, STANDALONE, code);
    let run = execute(&s, &[s.clone()], settings).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let (outcome, detail) = finish(&run, 60);
    (outcome, detail, text(&run))
}

/// Whether this language's interpreter is on the machine. Says so when it is not.
fn installed(language: &str) -> bool {
    match runtime_now(language) {
        Runtime::Found { .. } => true,
        other => {
            eprintln!("SKIPPED: {language} is not installed here ({other:?}), so its runtime was not exercised");
            false
        }
    }
}

// ------------------------------------------------------------------------------------------ setup

#[test]
fn built_in_manifests_are_sound() {
    let langs = languages();
    let mut ids: Vec<&str> = langs.iter().map(|l| l.id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), langs.len(), "language ids repeat");
    for l in langs {
        assert!(!l.name.is_empty() && !l.extensions.is_empty() && !l.starter.trim().is_empty() && !l.about.is_empty(), "{}", l.id);
        assert!(!targets(&l.id).is_empty(), "{} has nowhere to run", l.id);
        for c in &l.commands {
            assert!(!c.run.is_empty() && !c.version.is_empty(), "{}", l.id);
        }
    }
    assert_eq!(crate::emulation::check(&language(LUAU).unwrap().starter), None);
    for a in adapters::adapters() {
        assert!(["rcon", "roblox-cloud", "unavailable"].contains(&a.kind.as_str()), "{}", a.id);
        assert!(!a.name.is_empty() && !a.game.is_empty() && !a.languages.is_empty(), "{}", a.id);
        assert!(a.languages.iter().all(|l| language(l).is_some()), "{} names a language that does not exist", a.id);
        assert!(if a.kind == "unavailable" { !a.reason.is_empty() } else { !a.setup.is_empty() }, "{}", a.id);
        assert!(a.kind != "rcon" || a.default_port != 0, "{}", a.id);
    }
    assert_eq!(language_for_extension(".py").map(|l| l.id.as_str()), Some("python"));
    assert_eq!(language_for_extension("LUAU").map(|l| l.id.as_str()), Some(LUAU));
    assert_eq!(language_for_extension("exe"), None);
}

#[test]
fn targets_say_what_kind_of_place_they_are() {
    let class = |lang: &str, id: &str| target(lang, id).map(|t| t.class);
    assert_eq!(class(LUAU, STANDALONE), Some(Class::Sandboxed));
    assert_eq!(class(LUAU, SIMULATION), Some(Class::Simulated));
    assert_eq!(class(LUAU, "roblox-cloud"), Some(Class::Game));
    assert_eq!(class(LUAU, "roblox-client"), Some(Class::Unavailable));
    assert_eq!(class("python", STANDALONE), Some(Class::Local));
    assert_eq!(class("python", SIMULATION), None);
    assert_eq!(class("lua", "factorio-rcon"), Some(Class::Game));
    assert_eq!(class("mcfunction", "minecraft-rcon"), Some(Class::Game));
    // A language that only exists inside a game has no standalone target.
    assert_eq!(class("mcfunction", STANDALONE), None);
    assert_eq!(runtime_now("mcfunction"), Runtime::GameOnly);
}

#[test]
fn v1_25_emulation_scripts_are_carried_over() {
    let old = r#"[{"name":"Greeter","kind":"LocalScript","code":"print(1)","enabled":false},{"name":"Server","kind":"Script","code":"print(2)"}]"#;
    let saved = migrate(serde_json::from_str(old).unwrap());
    assert_eq!(saved.scripts.len(), 2);
    assert_eq!(saved.scripts[0], ExecScript { name: "Greeter".into(), language: LUAU.into(), target: SIMULATION.into(), kind: ScriptKind::LocalScript, code: "print(1)".into(), enabled: false });
    assert!(saved.scripts[1].enabled && saved.scripts[1].kind == ScriptKind::Script);
    assert_eq!(saved.settings, Settings::default());
    // The new file reads back the same, and tolerates fields a later version might add or drop.
    let again: Saved = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
    assert_eq!(again, saved);
    let sparse: Saved = serde_json::from_str(r#"{"scripts":[{"name":"A","code":"x"}],"settings":{"memory_mb":64},"later":1}"#).unwrap();
    assert_eq!((sparse.scripts[0].language.as_str(), sparse.scripts[0].target.as_str(), sparse.settings.memory_mb, sparse.settings.luau_timeout_s), (LUAU, SIMULATION, 64, 10));
}

#[test]
fn secrets_are_encrypted_at_rest() {
    let mut c = Connection::default();
    c.set_secret("hunter2 ünï");
    assert!(!c.secret.is_empty() && !c.secret.contains("hunter2"));
    assert_eq!(c.secret(), "hunter2 ünï");
    c.set_secret("");
    assert_eq!((c.secret.as_str(), c.secret().as_str()), ("", ""));
    assert_eq!(secret::reveal("not hex"), None);
    assert_eq!(secret::reveal("00ff00ff"), None);
}

// ------------------------------------------------------------------------------------------- Luau

#[test]
fn luau_runs_synchronous_asynchronous_and_event_driven_code() {
    let code = r#"
        local total = 0
        for i = 1, 10 do total += i end
        print(`sum {total}`)
        local order = {}
        task.spawn(function() task.wait(0.05) table.insert(order, "late") end)
        task.defer(function() table.insert(order, "deferred") end)
        table.insert(order, "first")
        task.delay(0.1, function() print(table.concat(order, ",")) end)
        local co = coroutine.wrap(function(a) local b = coroutine.yield(a + 1) return b * 2 end)
        print(co(1), co(5))
        type Point = { x: number, y: number }
        local p: Point = { x = 1, y = 2 }
        print(typeof(p), math.floor(os.clock()) >= 0, #buffer.tostring(buffer.create(4)))
    "#;
    let (outcome, _, out) = standalone("LuauBasics", LUAU, code, &Settings::default());
    assert_eq!(outcome, Outcome::Finished, "{out}");
    for want in ["sum 55", "first,deferred,late", "2 10", "table true 4"] {
        assert!(out.contains(want), "missing {want}:\n{out}");
    }
}

#[test]
fn luau_standalone_is_sandboxed_and_has_no_simulated_game() {
    let code = r#"
        print("game", game, workspace, Instance, Vector3)
        print("os", os.execute, os.remove, os.getenv, io, require, package, debug.getregistry, debug.sethook)
        print("loadstring", pcall(loadstring, "return 1"))
        print(pcall(function() return getfenv(0).pl end))
        print(pcall(function() string.gsub = nil end))
    "#;
    let (outcome, _, out) = standalone("LuauSandbox", LUAU, code, &Settings::default());
    assert_eq!(outcome, Outcome::Finished, "{out}");
    assert!(out.contains("game nil nil nil nil"), "{out}");
    assert!(out.contains("os nil nil nil nil nil nil nil nil"), "{out}");
    assert!(out.contains("loadstring false"), "{out}");
    assert!(out.contains("true nil"), "{out}");
    assert!(out.contains("false") && out.contains("readonly"), "{out}");
}

#[test]
fn luau_errors_name_the_script_and_line() {
    let (outcome, detail, out) = standalone("Broken", LUAU, "print('before')\nlocal t = nil\nprint(t.field)\n", &Settings::default());
    assert_eq!((outcome, detail.as_str()), (Outcome::Failed, "1 error"), "{out}");
    assert!(out.contains("before") && out.contains("Broken:3:") && out.contains("attempt to index nil"), "{out}");
    let (outcome, _, out) = standalone("Typo", LUAU, "print('never')\nlocal = 5\n", &Settings::default());
    assert_eq!(outcome, Outcome::Failed, "{out}");
    assert!(out.contains("Typo:2:") && !out.contains("never"), "{out}");
    let found = run_of(&script("Broken", LUAU, STANDALONE, "")).unwrap().diagnostics();
    assert_eq!(found.first().map(|d| d.line), Some(Some(3)), "{found:?}");
}

#[test]
fn luau_limits_end_runaway_scripts_and_stop_always_works() {
    let mut tight = Settings::default();
    tight.luau_timeout_s = 1;
    let began = Instant::now();
    let (outcome, _, out) = standalone("Spin", LUAU, "print('spinning') while true do end", &tight);
    assert_eq!(outcome, Outcome::TimedOut, "{out}");
    assert!(out.contains("Script timeout") && began.elapsed() < Duration::from_secs(8), "{out}");

    tight.memory_mb = 16;
    let (outcome, _, out) = standalone("Hog", LUAU, "local t = {} for i = 1, 1e9 do t[i] = string.rep('x', 1000) .. i end", &tight);
    assert_eq!(outcome, Outcome::Failed, "{out}");
    assert!(out.contains("not enough memory"), "{out}");
    // Used up in small pieces, there is no room left even to write the message in.
    for piece in ["{ i }", "function() return i end", "'piece ' .. i", "table.create(4, i)"] {
        let (outcome, _, out) = standalone("Nibble", LUAU, &format!("local last = nil for i = 1, 1e9 do last = {{ last, {piece} }} end"), &tight);
        assert_eq!(outcome, Outcome::Failed, "{piece}: {out}");
        assert!(out.contains("not enough memory") && !out.contains("nil"), "{piece}: {out}");
    }

    for code in ["while true do task.wait() end", "while true do end"] {
        let s = script("Forever", LUAU, STANDALONE, code);
        let run = execute(&s, &[s.clone()], &Settings::default()).unwrap();
        std::thread::sleep(Duration::from_millis(120));
        assert!(run.running());
        run.job.stop();
        assert_eq!(finish(&run, 5).0, Outcome::Stopped);
    }
}

#[test]
fn several_scripts_run_at_once_and_restart_replaces_a_run() {
    let scripts: Vec<ExecScript> = (1..=4).map(|i| script(&format!("Worker{i}"), LUAU, STANDALONE, &format!("for n = 1, 5 do task.wait(0.03) end print('worker {i} done')"))).collect();
    let runs: Vec<_> = scripts.iter().map(|s| execute(s, &scripts, &Settings::default()).unwrap()).collect();
    assert!(runs.iter().all(|r| r.running()), "they should overlap");
    assert!(active().iter().filter(|r| r.title.starts_with("Worker")).count() >= 4);
    for (i, r) in runs.iter().enumerate() {
        assert_eq!(finish(r, 20).0, Outcome::Finished);
        assert!(text(r).contains(&format!("worker {} done", i + 1)));
    }
    // Executing a script that is still running stops the old run first.
    let s = script("Persistent", LUAU, STANDALONE, "while true do task.wait(0.02) end");
    let first = execute(&s, &[s.clone()], &Settings::default()).unwrap();
    let second = execute(&s, &[s.clone()], &Settings::default()).unwrap();
    assert_eq!(finish(&first, 5).0, Outcome::Stopped);
    assert!(second.running() && first.id != second.id);
    assert_eq!(run_of(&s).map(|r| r.id), Some(second.id));
    second.job.stop();
    finish(&second, 5);

    tick();
    let past = history();
    for name in ["Worker1", "Worker4", "Persistent"] {
        let entry = past.iter().find(|p| p.script == name).unwrap_or_else(|| panic!("{name} is not in the history"));
        assert_eq!((entry.language.as_str(), entry.class.as_str(), entry.target.as_str()), ("Luau", "Sandboxed", "Standalone Luau"));
    }
    assert_eq!(past.iter().find(|p| p.script == "Worker1").unwrap().outcome, "Finished");
}

#[test]
fn the_roblox_simulation_is_a_target_and_is_labelled_simulated() {
    let server = ExecScript { kind: ScriptKind::Script, ..script("SimServer", LUAU, SIMULATION, "local r = Instance.new('RemoteEvent') r.Name = 'Ping' r.Parent = game.ReplicatedStorage r.OnServerEvent:Connect(function(p, n) print('server got', n, 'from', p.Name) end)") };
    let client = ExecScript { kind: ScriptKind::LocalScript, ..script("SimClient", LUAU, SIMULATION, "game.ReplicatedStorage:WaitForChild('Ping'):FireServer(7) print('client is', game.Players.LocalPlayer.Name)") };
    let off = ExecScript { enabled: false, ..script("SimOff", LUAU, SIMULATION, "print('switched off ran')") };
    let other = script("NotSim", LUAU, STANDALONE, "print('standalone ran in the world')");
    let all = vec![server.clone(), client, off, other];
    let run = execute(&server, &all, &Settings::default()).unwrap();
    assert_eq!((run.title.as_str(), run.target.class, run.target.class.label()), ("Roblox simulation", Class::Simulated, "Simulated"));
    wait_for(&run, "server got 7 from Player1");
    wait_for(&run, "client is Player1");
    assert!(run.job.takes_commands() && run.job.can_pause());
    run.job.command("print('command sees', #game.Players:GetPlayers(), 'player')".into());
    wait_for(&run, "command sees 1 player");
    let out = text(&run);
    assert!(!out.contains("switched off ran") && !out.contains("standalone ran"), "{out}");
    run.job.stop();
    assert_eq!(finish(&run, 10).0, Outcome::Stopped);
}

// ------------------------------------------------------------------------------------- permissions

#[test]
fn programs_and_game_connections_need_permission_first() {
    let py = script("NeedsLeave", "python", STANDALONE, "print('ran without asking')");
    match execute(&py, &[py.clone()], &Settings::default()) {
        Err(Refusal::Permission { id, ask }) => assert!(id == "run:python" && ask.contains("not sandbox"), "{id}: {ask}"),
        other => panic!("{:?}", other.map(|r| r.title.clone())),
    }
    let mc = script("NeedsLeave", "mcfunction", "minecraft-rcon", "say hi");
    assert!(matches!(execute(&mc, &[mc.clone()], &Settings::default()), Err(Refusal::Permission { id, .. }) if id == "connect:minecraft-rcon"));
    // Sandboxed and simulated runs need none.
    assert_eq!(permission_for(&script("A", LUAU, STANDALONE, "")), None);
    assert_eq!(permission_for(&script("A", LUAU, SIMULATION, "")), None);
    assert!(runs().iter().all(|r| r.title != "NeedsLeave"));
}

#[test]
fn a_target_the_language_cannot_use_is_refused_with_the_reason() {
    let wrong = script("Wrong", "python", SIMULATION, "print(1)");
    assert!(matches!(execute(&wrong, &[], &allow_all()), Err(Refusal::Compatibility(t)) if t.contains("cannot run on the target")));
    let unknown = script("Unknown", "cobol", STANDALONE, "");
    assert!(matches!(execute(&unknown, &[], &allow_all()), Err(Refusal::Compatibility(t)) if t.contains("not installed in Padloom")));
    // The Roblox client has no scripting interface: it says so and runs nothing, simulated or not.
    let client = script("Inject", LUAU, "roblox-client", "print(game.Players.LocalPlayer)");
    match execute(&client, &[client.clone()], &allow_all()) {
        Err(Refusal::Compatibility(t)) => assert!(t.contains("does not provide any interface") && t.contains("Padloom does not do that"), "{t}"),
        other => panic!("{:?}", other.map(|r| r.title.clone())),
    }
    assert!(matches!(adapters::link(adapters::adapter("roblox-client").unwrap(), &allow_all()), Link::Unavailable(_)));
    assert!(runs().iter().all(|r| r.title != "Inject"));
}

// ------------------------------------------------------------------------------ external runtimes

#[test]
fn python_runs_as_a_real_program() {
    if !installed("python") {
        return;
    }
    let all = allow_all();
    let code = "import sys, os, asyncio\nprint('py', sys.version_info[0], os.path.basename(sys.argv[0]))\nasync def main():\n    await asyncio.sleep(0.05)\n    print('async ünï done')\nasyncio.run(main())\nprint('warn', file=sys.stderr)\n";
    let (outcome, detail, out) = standalone("PyBasics", "python", code, &all);
    assert_eq!((outcome, detail.as_str()), (Outcome::Finished, "exit code 0"), "{out}");
    assert!(out.contains("[Info] py 3 PyBasics.py") && out.contains("[Info] async ünï done") && out.contains("[Error] warn"), "{out}");

    let (outcome, detail, out) = standalone("PyError", "python", "print('start')\nvalue = 1\nprint(undefined_name)\n", &all);
    assert_eq!((outcome, detail.as_str()), (Outcome::Failed, "exit code 1"), "{out}");
    assert!(out.contains("NameError") && out.contains("line 3"), "{out}");
    let found = run_of(&script("PyError", "python", STANDALONE, "")).unwrap().diagnostics();
    assert!(found.len() == 1 && found[0].line == Some(3) && found[0].text.contains("NameError"), "{found:?}");
}

#[test]
fn a_program_can_be_stopped_with_everything_it_started() {
    if !installed("python") {
        return;
    }
    // A persistent script that starts a child of its own: Stop must end both.
    let code = "import subprocess, sys, time\nchild = subprocess.Popen([sys.executable, '-c', 'import time\\nwhile True: time.sleep(0.2)'])\nprint('child', child.pid, flush=True)\nwhile True:\n    time.sleep(0.1)\n";
    let s = script("PyTree", "python", STANDALONE, code);
    let run = execute(&s, &[s.clone()], &allow_all()).unwrap();
    wait_for(&run, "child ");
    let pid: u32 = text(&run).split("child ").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
    assert!(crate::platform::process_alive(pid));
    run.job.stop();
    assert_eq!(finish(&run, 10).0, Outcome::Stopped);
    let began = Instant::now();
    while crate::platform::process_alive(pid) {
        assert!(began.elapsed() < Duration::from_secs(5), "the script's child process outlived Stop");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_program_is_held_to_the_time_and_memory_limits() {
    if !installed("python") {
        return;
    }
    let mut limited = allow_all();
    // Long enough for a slow machine to start Python before the limit ends it: a build
    // machine has taken more than five seconds over that.
    limited.time_limit_s = 15;
    let began = Instant::now();
    let (outcome, _, out) = standalone("PySlow", "python", "import time\nprint('sleeping', flush=True)\ntime.sleep(60)\n", &limited);
    assert_eq!(outcome, Outcome::TimedOut, "{out}");
    assert!(out.contains("sleeping") && out.contains("15 second limit") && began.elapsed() < Duration::from_secs(45), "{out}");

    let mut small = allow_all();
    small.memory_mb = 96;
    let (outcome, _, out) = standalone("PyHog", "python", "data = []\ntry:\n    while True:\n        data.append(bytearray(16 * 1024 * 1024))\nexcept MemoryError:\n    print('out of memory after', len(data) * 16, 'MB')\n    raise SystemExit(3)\n", &small);
    assert_eq!(outcome, Outcome::Failed, "{out}");
    let mb: u32 = out.split("out of memory after ").nth(1).and_then(|t| t.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("no memory error:\n{out}"));
    assert!(mb <= 96, "used {mb} MB with a 96 MB limit");
}

#[test]
fn javascript_runs_on_node() {
    if !installed("javascript") {
        return;
    }
    let code = "console.log('node', typeof process.version);\nsetTimeout(() => console.log('timer fired'), 50);\nPromise.resolve(6).then(v => console.log('promise', v * 7));\nprocess.on('exit', code => console.log('exiting', code));\n";
    let (outcome, _, out) = standalone("JsBasics", "javascript", code, &allow_all());
    assert_eq!(outcome, Outcome::Finished, "{out}");
    for want in ["node string", "timer fired", "promise 42", "exiting 0"] {
        assert!(out.contains(want), "missing {want}:\n{out}");
    }
    let (outcome, _, out) = standalone("JsError", "javascript", "console.log('start');\nconst a = 1;\nnotDefined();\n", &allow_all());
    assert_eq!(outcome, Outcome::Failed, "{out}");
    assert!(out.contains("ReferenceError") && out.contains("JsError.js:3"), "{out}");
    let found = run_of(&script("JsError", "javascript", STANDALONE, "")).unwrap().diagnostics();
    assert!(found.len() == 1 && found[0].line == Some(3) && found[0].text.contains("ReferenceError"), "{found:?}");
}

#[test]
fn powershell_runs_scripts() {
    if !installed("powershell") {
        return;
    }
    let code = "Write-Output \"ps $($PSVersionTable.PSVersion.Major -ge 5)\"\n$sum = (1..10 | Measure-Object -Sum).Sum\nWrite-Output \"sum $sum\"\n";
    let (outcome, _, out) = standalone("PsBasics", "powershell", code, &allow_all());
    assert_eq!(outcome, Outcome::Finished, "{out}");
    assert!(out.contains("ps True") && out.contains("sum 55"), "{out}");
    let (outcome, _, out) = standalone("PsError", "powershell", "Write-Output 'start'\nthrow 'deliberate failure'\n", &allow_all());
    assert_eq!(outcome, Outcome::Failed, "{out}");
    assert!(out.contains("start") && out.contains("deliberate failure"), "{out}");
}

#[test]
fn a_language_whose_interpreter_is_missing_says_so() {
    // Nothing on PATH is called this, so the language is reported missing rather than run by
    // something else.
    let ghost = Language { id: "ghost".into(), name: "Ghost".into(), commands: vec![Candidate { run: vec!["padloom-no-such-interpreter".into()], version: vec!["--version".into()] }], ..Language::default() };
    assert_eq!(detect(&ghost), Runtime::Missing);
    assert_eq!(detect(language("mcfunction").unwrap()), Runtime::GameOnly);
    assert_eq!(detect(language(LUAU).unwrap()), Runtime::Builtin);
    assert_eq!(find_on_path("padloom-no-such-interpreter"), None);
}

#[test]
fn error_messages_give_up_their_line_numbers() {
    assert_eq!(line_in("Broken:3: attempt to index nil with 'field'"), Some(3));
    assert_eq!(line_in("  File \"C:\\Temp\\run\\a.py\", line 12, in <module>"), Some(12));
    assert_eq!(line_in("C:\\Temp\\run\\JsError.js:3"), Some(3));
    assert_eq!(line_in("At C:\\Temp\\run\\a.ps1:7 char:1"), Some(7));
    assert_eq!(line_in("+ CategoryInfo : OperationStopped"), None);
    assert_eq!(line_in("finished at 12:30:05"), None);
    assert_eq!(line_in("no numbers here"), None);
}

// ------------------------------------------------------------------------------------------- RCON

fn packet(id: i32, kind: i32, body: &str) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&(body.len() as i32 + 10).to_le_bytes());
    p.extend_from_slice(&id.to_le_bytes());
    p.extend_from_slice(&kind.to_le_bytes());
    p.extend_from_slice(body.as_bytes());
    p.extend_from_slice(&[0, 0]);
    p
}

/// A local server that speaks RCON the way the real ones do. `source` adds the empty packet
/// Source sends before a sign-in result; `marker` answers the empty follow-up packet, as
/// Minecraft and Source do and Factorio does not. Returns its port and the commands it received.
fn rcon_server(password: &'static str, source: bool, marker: bool, reply: fn(&str) -> Vec<String>) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let log = log.clone();
            std::thread::spawn(move || {
                let mut stream: TcpStream = stream;
                let mut authed = false;
                loop {
                    let mut head = [0u8; 4];
                    if stream.read_exact(&mut head).is_err() {
                        return;
                    }
                    let mut rest = vec![0u8; i32::from_le_bytes(head) as usize];
                    if stream.read_exact(&mut rest).is_err() {
                        return;
                    }
                    let id = i32::from_le_bytes(rest[0..4].try_into().unwrap());
                    let kind = i32::from_le_bytes(rest[4..8].try_into().unwrap());
                    let body = String::from_utf8_lossy(&rest[8..rest.len() - 2]).into_owned();
                    let mut out = Vec::new();
                    match kind {
                        3 => {
                            authed = body == password;
                            if source {
                                out.extend(packet(id, 0, ""));
                            }
                            out.extend(packet(if authed { id } else { -1 }, 2, ""));
                        }
                        2 if authed => {
                            lock(&log).push(body.clone());
                            for part in reply(&body) {
                                out.extend(packet(id, 0, &part));
                            }
                        }
                        0 if authed && marker => out.extend(packet(id, 0, "Unknown request 0")),
                        _ => {}
                    }
                    if stream.write_all(&out).is_err() {
                        return;
                    }
                }
            });
        }
    });
    (port, seen)
}

fn pointed_at(adapter: &str, port: u16, password: &str) -> Settings {
    let mut s = allow_all();
    let mut c = Connection { host: "127.0.0.1".into(), port, ..Connection::default() };
    c.set_secret(password);
    s.connections.insert(adapter.into(), c);
    s
}

#[test]
fn minecraft_commands_run_through_rcon_line_by_line() {
    fn reply(cmd: &str) -> Vec<String> {
        match cmd {
            "list" => vec!["There are 2 of a max of 20 players online: ".into(), "Alex, Steve".into()],
            "time set day" => vec!["Set the time to 1000".into()],
            other => vec![format!("[Server] {other}")],
        }
    }
    let (port, seen) = rcon_server("s3cret", false, true, reply);
    let settings = pointed_at("minecraft-rcon", port, "s3cret");
    let s = script("McRun", "mcfunction", "minecraft-rcon", "# a comment\n/say Hello from Padloom\n\n  time set day\nlist\n");
    let run = execute(&s, &[s.clone()], &settings).unwrap();
    assert_eq!(run.target.class, Class::Game);
    let (outcome, detail) = finish(&run, 20);
    let out = text(&run);
    assert_eq!((outcome, detail.as_str()), (Outcome::Finished, "3 commands sent"), "{out}");
    // Comments and blank lines are not sent, and the leading slash is dropped.
    assert_eq!(*lock(&seen), vec!["say Hello from Padloom", "time set day", "list"]);
    // A reply that came in two packets is read whole, and it is the server's own text.
    assert!(out.contains("There are 2 of a max of 20 players online: Alex, Steve") && out.contains("Set the time to 1000") && out.contains("> list"), "{out}");
    assert!(!out.contains("Unknown request"), "{out}");
}

#[test]
fn factorio_gets_the_whole_script_as_one_lua_command() {
    fn reply(cmd: &str) -> Vec<String> {
        vec![if cmd.contains("rcon.print") { "tick 4242".into() } else { String::new() }]
    }
    let (port, seen) = rcon_server("pw", false, false, reply);
    let settings = pointed_at("factorio-rcon", port, "pw");
    let code = "local t = game.tick\n-- a comment stays part of the Lua\nrcon.print('tick ' .. t)";
    let s = script("FactorioRun", "lua", "factorio-rcon", code);
    let run = execute(&s, &[s.clone()], &settings).unwrap();
    let (outcome, detail) = finish(&run, 20);
    assert_eq!((outcome, detail.as_str()), (Outcome::Finished, "1 command sent"), "{}", text(&run));
    assert_eq!(*lock(&seen), vec![format!("/silent-command {code}")]);
    assert!(text(&run).contains("tick 4242"));
    // A command with no output is fine too.
    let quiet = script("FactorioQuiet", "lua", "factorio-rcon", "game.speed = 1");
    let run = execute(&quiet, &[quiet.clone()], &settings).unwrap();
    assert_eq!(finish(&run, 20).0, Outcome::Finished, "{}", text(&run));
    // RCON cannot carry more than 4000 bytes in one command: refused before anything is sent.
    let long = script("FactorioLong", "lua", "factorio-rcon", &"x = 1 ".repeat(800));
    assert!(matches!(execute(&long, &[long.clone()], &settings), Err(Refusal::Compatibility(t)) if t.contains("at most 4000")));
    assert_eq!(lock(&seen).len(), 2);
}

#[test]
fn source_servers_sign_in_and_run_console_commands() {
    fn reply(cmd: &str) -> Vec<String> {
        vec![format!("ran: {cmd}\n")]
    }
    let (port, seen) = rcon_server("rc0n", true, true, reply);
    let settings = pointed_at("source-rcon", port, "rc0n");
    let s = script("SourceRun", "cfg", "source-rcon", "// comment\nstatus\nsv_gravity 400\n");
    let run = execute(&s, &[s.clone()], &settings).unwrap();
    assert_eq!(finish(&run, 20).0, Outcome::Finished, "{}", text(&run));
    assert_eq!(*lock(&seen), vec!["status", "sv_gravity 400"]);
    assert!(text(&run).contains("ran: sv_gravity 400"));
}

#[test]
fn a_game_that_cannot_be_reached_fails_with_the_reason_and_no_made_up_output() {
    let (port, seen) = rcon_server("right", false, true, |c| vec![c.to_string()]);
    // Wrong password.
    let s = script("McWrongPw", "mcfunction", "minecraft-rcon", "list");
    let run = execute(&s, &[s.clone()], &pointed_at("minecraft-rcon", port, "wrong")).unwrap();
    assert_eq!(finish(&run, 20).0, Outcome::Failed);
    assert!(text(&run).contains("refused the RCON password"), "{}", text(&run));
    assert!(lock(&seen).is_empty());
    // Nothing listening: a port that was just free.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let s = script("McDown", "mcfunction", "minecraft-rcon", "list");
    let run = execute(&s, &[s.clone()], &pointed_at("minecraft-rcon", free, "pw")).unwrap();
    let (outcome, detail) = finish(&run, 20);
    let out = text(&run);
    assert_eq!((outcome, detail.as_str()), (Outcome::Failed, "could not connect"), "{out}");
    assert!(out.contains("Could not connect to 127.0.0.1") && out.lines().count() == 1, "{out}");
    // Not set up at all.
    let s = script("McNoPw", "mcfunction", "minecraft-rcon", "list");
    assert!(matches!(execute(&s, &[s.clone()], &allow_all()), Err(Refusal::Compatibility(t)) if t.contains("RCON password")));
}

#[test]
fn connection_status_is_checked_against_the_server() {
    let (port, _) = rcon_server("pw", false, true, |c| vec![c.to_string()]);
    let a = adapters::adapter("source-rcon").unwrap();
    assert!(matches!(adapters::link(a, &allow_all()), Link::NotConfigured(_)));
    let wait = |settings: &Settings| {
        let began = Instant::now();
        loop {
            match adapters::link(a, settings) {
                Link::Checking if began.elapsed() < Duration::from_secs(15) => std::thread::sleep(Duration::from_millis(20)),
                link => return link,
            }
        }
    };
    assert!(matches!(wait(&pointed_at("source-rcon", port, "pw")), Link::Connected(t) if t.contains(&port.to_string())));
    assert!(matches!(wait(&pointed_at("source-rcon", port, "nope")), Link::Failed(t) if t.contains("password")));
    let cloud = adapters::adapter("roblox-cloud").unwrap();
    assert!(matches!(adapters::link(cloud, &allow_all()), Link::NotConfigured(_)));
    let mut set = allow_all();
    let mut c = Connection { universe: "12".into(), place: "x34".into(), ..Connection::default() };
    c.set_secret("key");
    set.connections.insert("roblox-cloud".into(), c.clone());
    assert!(matches!(adapters::link(cloud, &set), Link::NotConfigured(t) if t.contains("numbers")));
    c.place = "34".into();
    set.connections.insert("roblox-cloud".into(), c);
    assert!(matches!(adapters::link(cloud, &set), Link::Ready(_)));
}

#[test]
fn scripts_become_the_right_rcon_commands() {
    let mc = adapters::adapter("minecraft-rcon").unwrap();
    assert_eq!(adapters::rcon_commands(mc, "  /give @a diamond  \n#no\n\nsay # not a comment"), vec!["give @a diamond", "say # not a comment"]);
    let source = adapters::adapter("source-rcon").unwrap();
    assert_eq!(adapters::rcon_commands(source, "//x\n/kick bob"), vec!["/kick bob"]);
    let factorio = adapters::adapter("factorio-rcon").unwrap();
    assert_eq!(adapters::rcon_commands(factorio, "  \n "), Vec::<String>::new());
}

// ------------------------------------------------------------------------------ Roblox Open Cloud

/// A local HTTP server that answers like Roblox's Luau Execution API: create a task, report it
/// as processing once and then finished, and serve its logs. Returns its address and every
/// request line it saw.
fn roblox_server() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        let scripts: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let polls: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut request = String::new();
            if reader.read_line(&mut request).is_err() {
                continue;
            }
            let (mut length, mut key) = (0usize, String::new());
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(v) = lower.strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
                if lower.starts_with("x-api-key:") {
                    key = line[10..].trim().to_string();
                }
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).ok();
            let request = request.trim().trim_end_matches(" HTTP/1.1").to_string();
            lock(&log).push(request.clone());
            let (method, path) = request.split_once(' ').unwrap_or(("", ""));
            let (status, json) = if key != "good-key" {
                ("401 Unauthorized", serde_json::json!({ "code": "UNAUTHENTICATED", "message": "Invalid API Key" }))
            } else if method == "POST" && path == "/cloud/v2/universes/111/places/222/luau-execution-session-tasks" {
                let script = serde_json::from_slice::<serde_json::Value>(&body).ok().and_then(|v| v["script"].as_str().map(str::to_string)).unwrap_or_default();
                let mut scripts = lock(&scripts);
                scripts.push(script);
                ("200 OK", serde_json::json!({ "path": format!("universes/111/places/222/versions/9/luau-execution-sessions/s1/tasks/t{}", scripts.len() - 1), "state": "PROCESSING" }))
            } else if method == "POST" {
                ("404 Not Found", serde_json::json!({ "code": "NOT_FOUND", "message": "Place not found" }))
            } else if let Some(task) = path.strip_suffix("/logs") {
                let n: usize = task.rsplit("/t").next().and_then(|n| n.parse().ok()).unwrap_or(0);
                let script = lock(&scripts).get(n).cloned().unwrap_or_default();
                ("200 OK", serde_json::json!({ "luauExecutionSessionTaskLogs": [{ "path": format!("{task}/logs/1"), "messages": [format!("ran {} bytes on Roblox", script.len()), "Workspace has 4 children"] }] }))
            } else {
                let n: usize = path.rsplit("/t").next().and_then(|n| n.parse().ok()).unwrap_or(0);
                let script = lock(&scripts).get(n).cloned().unwrap_or_default();
                let mut polls = lock(&polls);
                let count = polls.entry(path.to_string()).or_insert(0);
                *count += 1;
                if *count < 2 || script.contains("never ends") {
                    ("200 OK", serde_json::json!({ "path": path.trim_start_matches("/cloud/v2/"), "state": "PROCESSING" }))
                } else if script.contains("error(") {
                    ("200 OK", serde_json::json!({ "state": "FAILED", "error": { "code": "SCRIPT_ERROR", "message": "Task:1: boom" } }))
                } else {
                    ("200 OK", serde_json::json!({ "state": "COMPLETE", "output": { "results": [42, "done"] } }))
                }
            };
            let text = json.to_string();
            let mut stream = reader.into_inner();
            stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).as_bytes()).ok();
        }
    });
    (base, seen)
}

fn cloud_run(base: &str, key: &str, place: &str, code: &str) -> (Arc<adapters::Remote>, Outcome, String) {
    let job = adapters::start_cloud(base.into(), key.into(), "111".into(), place.into(), code.into(), Duration::from_millis(15));
    let began = Instant::now();
    loop {
        if let Some((_, outcome, _)) = job.ended() {
            let out = job.log(0).0.iter().map(|l| format!("[{:?}] {}", l.level, l.text)).collect::<Vec<_>>().join("\n");
            return (job, outcome, out);
        }
        assert!(began.elapsed() < Duration::from_secs(30), "the cloud run did not end");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn roblox_open_cloud_creates_a_task_waits_and_prints_its_logs_and_results() {
    let (base, seen) = roblox_server();
    let (_, outcome, out) = cloud_run(&base, "good-key", "222", "print(#workspace:GetChildren()) return 42, 'done'");
    assert_eq!(outcome, Outcome::Finished, "{out}");
    assert!(out.contains("Roblox started the task") && out.contains("ran 49 bytes on Roblox") && out.contains("Workspace has 4 children") && out.contains("Returned: 42, done"), "{out}");
    let requests = lock(&seen).clone();
    assert_eq!(requests[0], "POST /cloud/v2/universes/111/places/222/luau-execution-session-tasks");
    let task = "/cloud/v2/universes/111/places/222/versions/9/luau-execution-sessions/s1/tasks/t0";
    assert!(requests.iter().filter(|r| **r == format!("GET {task}")).count() >= 2, "it should poll until the task is done: {requests:?}");
    assert_eq!(requests.last().unwrap(), &format!("GET {task}/logs"));
}

#[test]
fn roblox_open_cloud_reports_script_errors_bad_keys_and_wrong_places() {
    let (base, seen) = roblox_server();
    let (_, outcome, out) = cloud_run(&base, "good-key", "222", "error('boom')");
    assert_eq!(outcome, Outcome::Failed, "{out}");
    assert!(out.contains("[Error] SCRIPT_ERROR: Task:1: boom") && out.contains("on Roblox"), "{out}");
    let (_, outcome, out) = cloud_run(&base, "bad-key", "222", "print(1)");
    assert_eq!(outcome, Outcome::Failed, "{out}");
    assert!(out.contains("Roblox answered 401: Invalid API Key") && out.contains("Check the API key") && out.lines().count() == 1, "{out}");
    let (_, outcome, out) = cloud_run(&base, "good-key", "999", "print(1)");
    assert_eq!(outcome, Outcome::Failed, "{out}");
    assert!(out.contains("404") && out.contains("universe ID and place ID"), "{out}");
    // Stop ends the wait and says the task may go on.
    let job = adapters::start_cloud(base.clone(), "good-key".into(), "111".into(), "222".into(), "-- never ends".into(), Duration::from_millis(15));
    std::thread::sleep(Duration::from_millis(150));
    assert!(job.ended().is_none());
    job.stop();
    let began = Instant::now();
    while job.ended().is_none() {
        assert!(began.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(job.ended().unwrap().1, Outcome::Stopped);
    assert!(job.log(0).0.iter().any(|l| l.text.contains("no way to cancel")));
    // Nobody home at all.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let (_, outcome, out) = cloud_run(&format!("http://127.0.0.1:{free}"), "good-key", "222", "print(1)");
    assert_eq!(outcome, Outcome::Failed, "{out}");
    assert!(out.contains("Could not reach Roblox"), "{out}");
    assert!(lock(&seen).len() >= 6);
}

#[test]
fn roblox_open_cloud_needs_its_settings_before_it_runs() {
    let s = script("CloudNoKey", LUAU, "roblox-cloud", "print(1)");
    assert!(matches!(execute(&s, &[s.clone()], &allow_all()), Err(Refusal::Compatibility(t)) if t.contains("API key")));
    assert!(matches!(execute(&s, &[s.clone()], &Settings::default()), Err(Refusal::Permission { id, ask }) if id == "connect:roblox-cloud" && ask.contains("apis.roblox.com")));
}
