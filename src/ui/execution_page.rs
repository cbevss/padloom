//! Execution page: write scripts in any installed language, pick where each one runs, and watch
//! it run. This file is only the editor and the panels; `crate::execution` runs the scripts and
//! `crate::execution::adapters` talks to games.

use super::theme::*;
use super::App;
use crate::emulation::{self, Api, Draw};
use crate::execution::{self as exec, adapters, Class, ExecScript, Language, Level, Refusal, Runtime, Saved, ScriptKind, State, LUAU, PERMIT_INPUT, SIMULATION, STANDALONE};
use crate::model::Config;
use eframe::egui::{self, text::LayoutJob, vec2, Color32, FontId, RichText, Rounding, Stroke, TextFormat};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const INTRO: &str = "Write a script, choose its language and where it runs, and press Execute. Every target is labelled: Sandboxed and Local program run on this PC, Simulated runs in Padloom's stand-in Roblox world, and Live game runs in a real game through that game's own scripting interface.";

struct Example {
    name: &'static str,
    about: &'static str,
    language: &'static str,
    target: &'static str,
    kind: ScriptKind,
    code: &'static str,
}

const EXAMPLES: &[Example] = &[
    Example {
        name: "Services and LocalPlayer",
        about: "game:GetService, Players.LocalPlayer and keyboard input",
        language: LUAU,
        target: SIMULATION,
        kind: ScriptKind::LocalScript,
        code: "local Players = game:GetService(\"Players\")\nlocal UserInputService = game:GetService(\"UserInputService\")\nlocal RunService = game:GetService(\"RunService\")\n\nlocal player = Players.LocalPlayer\nlocal character = player.Character or player.CharacterAdded:Wait()\nlocal humanoid = character:WaitForChild(\"Humanoid\")\nprint(`Hello {player.Name}, walk speed is {humanoid.WalkSpeed}`)\n\nUserInputService.InputBegan:Connect(function(input, processed)\n    if processed then return end\n    if input.KeyCode == Enum.KeyCode.E then\n        print(\"E pressed at\", character:GetPivot().Position)\n    end\nend)\n\nhumanoid.Jumping:Connect(function(active)\n    if active then print(\"Jump!\") end\nend)\n\nlocal elapsed = 0\nRunService.Heartbeat:Connect(function(dt)\n    elapsed += dt\n    if elapsed >= 5 then\n        elapsed = 0\n        print(\"Still running, health\", humanoid.Health)\n    end\nend)\n",
    },
    Example {
        name: "Touch pad",
        about: "A part that changes colour and heals whoever steps on it",
        language: LUAU,
        target: SIMULATION,
        kind: ScriptKind::Script,
        code: "local Players = game:GetService(\"Players\")\nlocal TweenService = game:GetService(\"TweenService\")\n\nlocal pad = Instance.new(\"Part\")\npad.Name = \"Pad\"\npad.Anchored = true\npad.Size = Vector3.new(8, 1, 8)\npad.Position = Vector3.new(0, 0.5, -16)\npad.Color = Color3.fromRGB(0, 170, 255)\npad.Parent = workspace\n\nlocal busy = false\npad.Touched:Connect(function(hit)\n    local player = Players:GetPlayerFromCharacter(hit.Parent)\n    if not player or busy then return end\n    busy = true\n    print(player.Name, \"stepped on the pad\")\n    local humanoid = hit.Parent:FindFirstChildOfClass(\"Humanoid\")\n    if humanoid then humanoid.Health = humanoid.MaxHealth end\n    local flash = TweenService:Create(pad, TweenInfo.new(0.4, Enum.EasingStyle.Sine, Enum.EasingDirection.Out, 0, true), { Color = Color3.fromRGB(255, 200, 0) })\n    flash:Play()\n    flash.Completed:Wait()\n    busy = false\nend)\n",
    },
    Example {
        name: "Remote event (server)",
        about: "Pairs with \"Remote event (client)\": answers a request from the client",
        language: LUAU,
        target: SIMULATION,
        kind: ScriptKind::Script,
        code: "local ReplicatedStorage = game:GetService(\"ReplicatedStorage\")\n\nlocal remote = Instance.new(\"RemoteEvent\")\nremote.Name = \"Greet\"\nremote.Parent = ReplicatedStorage\n\nremote.OnServerEvent:Connect(function(player, message: string)\n    print(`Server got \"{message}\" from {player.Name}`)\n    remote:FireClient(player, string.upper(message))\nend)\n",
    },
    Example {
        name: "Remote event (client)",
        about: "Pairs with \"Remote event (server)\": press G to send a message",
        language: LUAU,
        target: SIMULATION,
        kind: ScriptKind::LocalScript,
        code: "local ReplicatedStorage = game:GetService(\"ReplicatedStorage\")\nlocal UserInputService = game:GetService(\"UserInputService\")\n\nlocal remote = ReplicatedStorage:WaitForChild(\"Greet\")\nremote.OnClientEvent:Connect(function(reply)\n    print(\"Client got back\", reply)\nend)\n\nremote:FireServer(\"hello\")\nUserInputService.InputBegan:Connect(function(input)\n    if input.KeyCode == Enum.KeyCode.G then\n        remote:FireServer(\"g pressed\")\n    end\nend)\n",
    },
    Example {
        name: "Luau: tasks and tables",
        about: "Plain Luau in the sandbox: no game, just the language and the task library",
        language: LUAU,
        target: STANDALONE,
        kind: ScriptKind::Script,
        code: "type Score = { name: string, points: number }\n\nlocal scores: { Score } = {\n    { name = \"Ada\", points = 42 },\n    { name = \"Lin\", points = 57 },\n}\ntable.sort(scores, function(a, b) return a.points > b.points end)\n\nfor place, score in scores do\n    print(`{place}. {score.name}: {score.points}`)\nend\n\ntask.spawn(function()\n    for i = 3, 1, -1 do\n        print(\"counting\", i)\n        task.wait(0.5)\n    end\n    print(\"done\")\nend)\n",
    },
    Example {
        name: "Python: files in a folder",
        about: "A real Python program: lists the largest files in your Downloads folder",
        language: "python",
        target: STANDALONE,
        kind: ScriptKind::Script,
        code: "from pathlib import Path\n\nfolder = Path.home() / \"Downloads\"\nfiles = [p for p in folder.iterdir() if p.is_file()]\nfiles.sort(key=lambda p: p.stat().st_size, reverse=True)\n\nprint(f\"{len(files)} files in {folder}\")\nfor p in files[:5]:\n    print(f\"{p.stat().st_size / 1_000_000:8.1f} MB  {p.name}\")\n",
    },
    Example {
        name: "JavaScript: timers and promises",
        about: "Runs on Node.js: asynchronous code that ends on its own",
        language: "javascript",
        target: STANDALONE,
        kind: ScriptKind::Script,
        code: "const wait = ms => new Promise(resolve => setTimeout(resolve, ms));\n\nasync function main() {\n    for (let i = 1; i <= 3; i++) {\n        await wait(400);\n        console.log(`step ${i}`);\n    }\n    return \"finished\";\n}\n\nmain().then(console.log);\n",
    },
    Example {
        name: "PowerShell: system summary",
        about: "Reads a few facts about this PC",
        language: "powershell",
        target: STANDALONE,
        kind: ScriptKind::Script,
        code: "$os = Get-CimInstance Win32_OperatingSystem\nWrite-Output \"Windows: $($os.Caption) $($os.Version)\"\nWrite-Output \"Up since: $($os.LastBootUpTime)\"\n\nGet-Process | Sort-Object WorkingSet64 -Descending | Select-Object -First 5 |\n    ForEach-Object { \"{0,8:N0} MB  {1}\" -f ($_.WorkingSet64 / 1MB), $_.ProcessName }\n",
    },
    Example {
        name: "Minecraft: set up a round",
        about: "Console commands for a Minecraft Java server you run, sent over RCON",
        language: "mcfunction",
        target: "minecraft-rcon",
        kind: ScriptKind::Script,
        code: "# One command per line, as in the server console.\nsay A new round starts now\ntime set day\nweather clear\ngamerule keepInventory true\nlist\n",
    },
    Example {
        name: "Factorio: game facts",
        about: "Lua that runs inside Factorio through its RCON console",
        language: "lua",
        target: "factorio-rcon",
        kind: ScriptKind::Script,
        code: "local hours = game.tick / 60 / 3600\nrcon.print(string.format(\"Map age: %.1f hours\", hours))\nrcon.print(\"Players online: \" .. #game.connected_players)\nfor _, force in pairs(game.forces) do\n    rcon.print(force.name .. \": \" .. force.rockets_launched .. \" rockets launched\")\nend\n",
    },
    Example {
        name: "Source server: status",
        about: "Console commands for a Source dedicated server you run",
        language: "cfg",
        target: "source-rcon",
        kind: ScriptKind::Script,
        code: "// One console command per line.\nstatus\nsay Server check from Padloom\n",
    },
    Example {
        name: "Roblox Open Cloud: count instances",
        about: "Runs on a Roblox server inside a place you own, through Open Cloud",
        language: LUAU,
        target: "roblox-cloud",
        kind: ScriptKind::Script,
        code: "local counts = {}\nfor _, inst in workspace:GetDescendants() do\n    counts[inst.ClassName] = (counts[inst.ClassName] or 0) + 1\nend\n\nfor class, n in counts do\n    print(class, n)\nend\nreturn #workspace:GetDescendants()\n",
    },
];

fn unique(list: &[ExecScript], base: &str) -> String {
    let mut name = base.to_string();
    let mut n = 2;
    while list.iter().any(|s| s.name == name) {
        name = format!("{base}{n}");
        n += 1;
    }
    name
}

fn starter(kind: ScriptKind) -> &'static str {
    match kind {
        ScriptKind::Script => "local Players = game:GetService(\"Players\")\n\nPlayers.PlayerAdded:Connect(function(player)\n    print(player.Name, \"joined\")\nend)\n",
        ScriptKind::LocalScript => "local Players = game:GetService(\"Players\")\nlocal player = Players.LocalPlayer\n\nprint(\"Hello\", player.Name)\n",
        ScriptKind::ModuleScript => "local Module = {}\n\nfunction Module.greet(name: string): string\n    return `Hello {name}`\nend\n\nreturn Module\n",
    }
}

/// Names that exist in plain Luau, for suggestions when a script is not in the Roblox simulation.
const LUAU_STD: &[&str] = &[
    "assert", "bit32", "buffer", "coroutine", "debug", "error", "getmetatable", "ipairs", "math", "next", "os", "pairs", "pcall", "print", "rawequal", "rawget", "rawlen", "rawset", "select", "setmetatable", "string", "table", "task", "tonumber",
    "tostring", "type", "typeof", "unpack", "utf8", "warn", "xpcall",
];
const LUAU_LIBS: &[&str] = &["bit32", "buffer", "coroutine", "debug", "math", "os", "string", "table", "task", "utf8"];

const KEYWORDS: &[&str] = &["and", "break", "continue", "do", "else", "elseif", "end", "export", "false", "for", "function", "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "type", "typeof", "until", "while"];

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Length of a long bracket opener (`[[`, `[=[` ...) at `i`, as its number of `=` signs.
fn long_bracket(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'[') {
        return None;
    }
    let mut j = i + 1;
    while b.get(j) == Some(&b'=') {
        j += 1;
    }
    (b.get(j) == Some(&b'[')).then_some(j - i - 1)
}

fn long_end(b: &[u8], from: usize, level: usize) -> usize {
    let mut i = from;
    while i < b.len() {
        if b[i] == b']' {
            let mut j = i + 1;
            while b.get(j) == Some(&b'=') {
                j += 1;
            }
            if j - i - 1 == level && b.get(j) == Some(&b']') {
                return j + 1;
            }
        }
        i += 1;
    }
    b.len()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok {
    Plain,
    Keyword,
    Known,
    String,
    Number,
    Comment,
}

/// Splits Luau source into coloured runs. Every byte belongs to exactly one run, in order.
fn tokens(code: &str, api: &Api) -> Vec<(Tok, std::ops::Range<usize>)> {
    let b = code.as_bytes();
    let known = |w: &str| ["globals", "types", "services"].iter().any(|l| api.lists.get(*l).is_some_and(|v| v.binary_search_by(|x| x.as_str().cmp(w)).is_ok()));
    let mut out: Vec<(Tok, std::ops::Range<usize>)> = Vec::new();
    let mut push = |tok: Tok, r: std::ops::Range<usize>| match out.last_mut() {
        Some((t, last)) if *t == tok && last.end == r.start => last.end = r.end,
        _ => out.push((tok, r)),
    };
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        if c == b'-' && b.get(i + 1) == Some(&b'-') {
            i = match long_bracket(b, i + 2) {
                Some(level) => long_end(b, i + 4 + level, level),
                None => b[i..].iter().position(|&x| x == b'\n').map_or(b.len(), |p| i + p),
            };
            push(Tok::Comment, start..i);
        } else if c == b'"' || c == b'\'' || c == b'`' {
            i += 1;
            while i < b.len() && b[i] != c && (b[i] != b'\n' || c == b'`') {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(b.len());
            push(Tok::String, start..i);
        } else if let Some(level) = long_bracket(b, i) {
            i = long_end(b, i + 2 + level, level);
            push(Tok::String, start..i);
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            while i < b.len() && (is_ident(b[i]) || b[i] == b'.') {
                i += 1;
            }
            push(Tok::Number, start..i);
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < b.len() && is_ident(b[i]) {
                i += 1;
            }
            let word = &code[start..i];
            let after_dot = start > 0 && (b[start - 1] == b'.' || b[start - 1] == b':');
            let tok = if after_dot {
                Tok::Plain
            } else if KEYWORDS.binary_search(&word).is_ok() {
                Tok::Keyword
            } else if known(word) {
                Tok::Known
            } else {
                Tok::Plain
            };
            push(tok, start..i);
        } else {
            // Anything else, kept whole so multi-byte characters are never split.
            i += 1;
            while i < b.len() && !b[i].is_ascii() {
                i += 1;
            }
            push(Tok::Plain, start..i);
        }
    }
    out
}

/// Colours for a language described by a manifest: comments, strings, numbers, keywords and the
/// names the manifest lists. Every byte belongs to exactly one run, in order.
fn tokens_generic(code: &str, lang: &Language) -> Vec<(Tok, std::ops::Range<usize>)> {
    let b = code.as_bytes();
    // PowerShell's Write-Output and Minecraft's save-all are single names.
    let dashed = lang.builtins.iter().chain(&lang.keywords).any(|w| w.contains('-'));
    let fold = lang.id == "powershell";
    let has = |list: &[String], w: &str| list.iter().any(|k| if fold { k.eq_ignore_ascii_case(w) } else { k == w });
    let mut out: Vec<(Tok, std::ops::Range<usize>)> = Vec::new();
    let mut push = |tok: Tok, r: std::ops::Range<usize>| match out.last_mut() {
        Some((t, last)) if *t == tok && last.end == r.start => last.end = r.end,
        _ => out.push((tok, r)),
    };
    let block = (lang.block_comment.len() == 2 && !lang.block_comment[0].is_empty()).then(|| (lang.block_comment[0].as_str(), lang.block_comment[1].as_str()));
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        let rest = &code[i..];
        if let Some((open, close)) = block.filter(|(open, _)| rest.starts_with(open)) {
            i = rest[open.len()..].find(close).map_or(b.len(), |p| i + open.len() + p + close.len());
            push(Tok::Comment, start..i);
        } else if lang.line_comments.iter().any(|p| !p.is_empty() && rest.starts_with(p.as_str())) {
            i = rest.find('\n').map_or(b.len(), |p| i + p);
            push(Tok::Comment, start..i);
        } else if c.is_ascii() && lang.quotes.contains(c as char) {
            let triple = [c, c, c];
            if rest.as_bytes().starts_with(&triple) {
                let close = std::str::from_utf8(&triple).unwrap_or("\"\"\"");
                i = rest[3..].find(close).map_or(b.len(), |p| i + 3 + p + 3);
            } else {
                i += 1;
                while i < b.len() && b[i] != c && (b[i] != b'\n' || c == b'`') {
                    i += if b[i] == b'\\' && i + 1 < b.len() { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
            }
            // An escape can step into the middle of a character; move on to its end.
            while i < b.len() && !code.is_char_boundary(i) {
                i += 1;
            }
            push(Tok::String, start..i);
        } else if c.is_ascii_digit() {
            while i < b.len() && (is_ident(b[i]) || b[i] == b'.') {
                i += 1;
            }
            push(Tok::Number, start..i);
        } else if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            i += 1;
            while i < b.len() && (is_ident(b[i]) || (dashed && b[i] == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_alphabetic))) {
                i += 1;
            }
            let word = &code[start..i];
            let tok = if has(&lang.keywords, word) {
                Tok::Keyword
            } else if has(&lang.builtins, word) {
                Tok::Known
            } else {
                Tok::Plain
            };
            push(tok, start..i);
        } else {
            i += 1;
            while i < b.len() && !b[i].is_ascii() {
                i += 1;
            }
            push(Tok::Plain, start..i);
        }
    }
    out
}

fn highlight(code: &str, lang: Option<&Language>, api: &Api) -> LayoutJob {
    let p = pal();
    let font = FontId::monospace(13.0);
    let mut job = LayoutJob::default();
    let toks = match lang {
        Some(l) if l.id != LUAU => tokens_generic(code, l),
        _ => tokens(code, api),
    };
    for (tok, range) in toks {
        let color = match tok {
            Tok::Plain => p.text,
            Tok::Keyword => p.accent,
            Tok::Known => lerp_color(p.text, p.teal, 0.75),
            Tok::String => p.face_y,
            Tok::Number => lerp_color(p.text, p.danger, 0.6),
            Tok::Comment => p.faint,
        };
        job.append(&code[range], 0.0, TextFormat { font_id: font.clone(), color, ..Default::default() });
    }
    job
}

#[derive(Clone, Default, PartialEq, Debug)]
struct Suggest {
    /// Bytes of the word being typed.
    start: usize,
    end: usize,
    items: Vec<String>,
    picked: usize,
}
/// What could go where the cursor (a byte offset) is.
fn suggest_roblox(code: &str, cursor: usize, api: &Api) -> Suggest {
    let none = Suggest::default();
    if cursor > code.len() || !code.is_char_boundary(cursor) {
        return none;
    }
    let b = code.as_bytes();
    let mut start = cursor;
    while start > 0 && is_ident(b[start - 1]) {
        start -= 1;
    }
    let prefix = &code[start..cursor];
    let before = &code[..start];
    let line = &before[before.rfind('\n').map_or(0, |p| p + 1)..];
    if line.contains("--") {
        return none;
    }
    let list = |name: &str| api.lists.get(name).cloned().unwrap_or_default();
    let mut all_when_empty = true;
    let source: Vec<String> = if let Some(call) = ["GetService(\"", "GetService('", "FindService(\""].iter().find(|c| before.ends_with(**c)) {
        let _ = call;
        list("services")
    } else if ["Instance.new(\"", "Instance.new('"].iter().any(|c| before.ends_with(c)) {
        list("classes")
    } else if ["IsA(\"", "FindFirstChildOfClass(\"", "FindFirstChildWhichIsA(\"", "FindFirstAncestorOfClass(\""].iter().any(|c| before.ends_with(c)) {
        let mut v = list("classes");
        v.extend(list("services"));
        v.extend(["BasePart", "GuiObject", "GuiButton", "Instance", "LuaSourceContainer", "BaseScript", "ValueBase"].map(String::from));
        v
    } else if before.ends_with('.') || before.ends_with(':') {
        // The dotted name before the cursor, e.g. `Enum.KeyCode` or `workspace`.
        let mut s = start - 1;
        while s > 0 && (is_ident(b[s - 1]) || b[s - 1] == b'.') {
            s -= 1;
        }
        let chain = &code[s..start - 1];
        let last = chain.rsplit('.').next().unwrap_or("");
        if chain == "Enum" {
            list("enums")
        } else if chain.starts_with("Enum.") && chain.matches('.').count() == 1 {
            api.members.get(chain).cloned().unwrap_or_default()
        } else {
            let class = match last {
                "game" => "DataModel",
                "workspace" => "Workspace",
                "script" => "Script",
                "player" | "LocalPlayer" => "Player",
                "character" | "Character" => "Model",
                "humanoid" => "Humanoid",
                "camera" | "CurrentCamera" => "Camera",
                "mouse" => "Mouse",
                other => other,
            };
            match api.members.get(class) {
                Some(m) => m.clone(),
                None => {
                    all_when_empty = false;
                    api.all_members.clone()
                }
            }
        }
    } else {
        all_when_empty = false;
        let mut v = list("globals");
        v.extend(list("types"));
        v.extend(KEYWORDS.iter().map(|k| k.to_string()));
        v
    };
    if line.matches('"').count() % 2 == 1 && !before.ends_with('"') {
        return none;
    }
    if prefix.is_empty() && !all_when_empty {
        return none;
    }
    let lower = prefix.to_ascii_lowercase();
    let mut items: Vec<String> = source.into_iter().filter(|s| s.len() > prefix.len() && s.to_ascii_lowercase().starts_with(&lower)).collect();
    items.sort_by(|a, b| (!a.starts_with(prefix), a.to_ascii_lowercase()).cmp(&(!b.starts_with(prefix), b.to_ascii_lowercase())));
    items.dedup();
    items.truncate(60);
    Suggest { start, end: cursor, items, picked: 0 }
}

/// Suggestions for Luau. In the Roblox simulation everything it emulates is offered; in the
/// sandbox only what plain Luau has, so nothing is suggested that would not exist when run.
fn suggest(code: &str, cursor: usize, api: &Api, roblox: bool) -> Suggest {
    let mut s = suggest_roblox(code, cursor, api);
    if roblox || s.items.is_empty() {
        return s;
    }
    let before = &code[..s.start];
    if before.ends_with('.') || before.ends_with(':') {
        let b = before.as_bytes();
        let mut from = before.len() - 1;
        while from > 0 && (is_ident(b[from - 1]) || b[from - 1] == b'.') {
            from -= 1;
        }
        if !LUAU_LIBS.contains(&&before[from..before.len() - 1]) {
            s.items.clear();
        }
    } else if before.ends_with('"') || before.ends_with('\'') {
        s.items.clear();
    } else {
        s.items.retain(|i| LUAU_STD.contains(&i.as_str()) || KEYWORDS.contains(&i.as_str()));
    }
    s
}

/// Suggestions for a manifest language: its keywords and listed names, and the names already
/// used in the script.
fn suggest_generic(code: &str, cursor: usize, lang: &Language) -> Suggest {
    let none = Suggest::default();
    if cursor > code.len() || !code.is_char_boundary(cursor) {
        return none;
    }
    let b = code.as_bytes();
    let dashed = lang.builtins.iter().chain(&lang.keywords).any(|w| w.contains('-'));
    let part = |c: u8| is_ident(c) || c == b'$' || (dashed && c == b'-');
    let mut start = cursor;
    while start > 0 && part(b[start - 1]) {
        start -= 1;
    }
    let prefix = &code[start..cursor];
    if prefix.len() < 2 || prefix.as_bytes()[0].is_ascii_digit() {
        return none;
    }
    let line = &code[code[..start].rfind('\n').map_or(0, |p| p + 1)..start];
    if lang.line_comments.iter().any(|c| !c.is_empty() && line.contains(c.as_str())) || lang.quotes.chars().any(|q| line.matches(q).count() % 2 == 1) {
        return none;
    }
    let mut words: Vec<String> = lang.keywords.iter().chain(&lang.builtins).cloned().collect();
    // Names the script itself uses, apart from the one being typed.
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_alphabetic() || b[i] == b'_' || b[i] == b'$' {
            let from = i;
            while i < b.len() && part(b[i]) {
                i += 1;
            }
            if i - from >= 3 && from != start {
                words.push(code[from..i].to_string());
            }
        } else {
            i += 1;
        }
    }
    let lower = prefix.to_ascii_lowercase();
    let mut items: Vec<String> = words.into_iter().filter(|w| w.len() > prefix.len() && w.to_ascii_lowercase().starts_with(&lower)).collect();
    items.sort_by(|a, b| (!a.starts_with(prefix), a.to_ascii_lowercase()).cmp(&(!b.starts_with(prefix), b.to_ascii_lowercase())));
    items.dedup();
    items.truncate(40);
    Suggest { start, end: cursor, items, picked: 0 }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Panel {
    #[default]
    Console,
    Running,
    History,
    Explorer,
    Preview,
    Reference,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    All,
    Warnings,
    Errors,
}

#[derive(Clone, Default)]
struct PageState {
    panel: Panel,
    filter: Filter,
    command: String,
    history: Vec<String>,
    inspect: i64,
    suggest: Suggest,
    /// The word a closed suggestion list was for, so Esc keeps it closed until the word changes.
    dismissed: Option<(usize, String)>,
    preview_focus: bool,
    reference_filter: String,
    /// Why the last Execute did not start, and for which script.
    refusal: Option<(String, Refusal)>,
    /// A run picked in the Running panel; otherwise the console follows the selected script.
    console_run: Option<u64>,
    /// What is typed in a password or API key box, per adapter, until it is saved.
    typed_secret: std::collections::BTreeMap<String, String>,
    snapshot_done: bool,
}

fn level_color(level: Level) -> Color32 {
    match level {
        Level::Info => pal().text,
        Level::Warn => pal().face_y,
        Level::Error => pal().danger,
    }
}

fn class_color(class: Class) -> Color32 {
    match class {
        Class::Sandboxed => pal().teal,
        Class::Local => pal().face_y,
        Class::Simulated => pal().accent,
        Class::Game => Color32::from_rgb(240, 140, 60),
        Class::Unavailable => pal().danger,
    }
}

/// The small coloured tag that says what kind of place a script runs in.
fn badge(ui: &mut egui::Ui, class: Class) -> egui::Response {
    let color = class_color(class);
    egui::Frame::none()
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.7)))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| ui.label(RichText::new(class.label()).size(11.5).color(color).family(semibold())))
        .response
        .on_hover_text(class.about())
}

fn duration(seconds: f32) -> String {
    if seconds < 60.0 {
        format!("{seconds:.1} s")
    } else {
        format!("{}:{:02}", seconds as u32 / 60, seconds as u32 % 60)
    }
}

fn ago(ms: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(ms);
    let s = now.saturating_sub(ms) / 1000;
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        _ => format!("{} d ago", s / 86_400),
    }
}

/// The short tag a script's tab shows for its language.
fn tag(script: &ExecScript) -> String {
    if script.language == LUAU && script.target == SIMULATION {
        return match script.kind {
            ScriptKind::Script => "S",
            ScriptKind::LocalScript => "L",
            ScriptKind::ModuleScript => "M",
        }
        .into();
    }
    exec::language(&script.language).and_then(|l| l.extensions.first()).map_or_else(|| "?".into(), |e| e.to_ascii_uppercase())
}

/// Makes a script's target one its language can use.
fn settle_target(script: &mut ExecScript) {
    let targets = exec::targets(&script.language);
    if !targets.iter().any(|t| t.id == script.target) {
        script.target = targets.first().map_or_else(|| STANDALONE.to_string(), |t| t.id.clone());
    }
}

fn execute(saved: &Saved, index: usize, st: &mut PageState) {
    let script = saved.scripts[index].clone();
    match exec::execute(&script, &saved.scripts, &saved.settings) {
        Ok(_) => {
            st.refusal = None;
            st.console_run = None;
            st.panel = Panel::Console;
        }
        Err(refusal) => st.refusal = Some((script.name, refusal)),
    }
}

fn permission_label(id: &str) -> String {
    if let Some(lang) = id.strip_prefix("run:") {
        return format!("Run {} scripts as programs on this PC", exec::language(lang).map_or(lang, |l| l.name.as_str()));
    }
    if let Some(a) = id.strip_prefix("connect:") {
        return format!("Connect to {}", adapters::adapter(a).map_or(a, |x| x.name.as_str()));
    }
    id.to_string()
}

impl App {
    pub(super) fn execution_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let saved_id = egui::Id::new("exec-saved");
        let sel_id = egui::Id::new("exec-sel");
        let state_id = egui::Id::new("exec-state");
        let mut saved: Saved = ctx.data_mut(|d| d.get_temp(saved_id)).unwrap_or_else(exec::load);
        let mut sel: usize = ctx.data(|d| d.get_temp(sel_id)).unwrap_or(0);
        let mut st: PageState = ctx.data_mut(|d| d.get_temp(state_id)).unwrap_or_default();
        // Dev aid (--snapshot ... execution): show the library scripts with the simulation running
        // instead of the user's own. PADLOOM_SNAPSHOT_EXECUTION picks the lower panel and, after
        // a comma, which script is selected.
        let snapshot = self.snapshot.is_some();
        if snapshot && !st.snapshot_done {
            st.snapshot_done = true;
            saved = Saved::default();
            for e in EXAMPLES {
                saved.scripts.push(ExecScript { name: e.name.replace(|c: char| !c.is_ascii_alphanumeric(), ""), language: e.language.into(), target: e.target.into(), kind: e.kind, code: e.code.into(), enabled: true });
            }
            let pick = std::env::var("PADLOOM_SNAPSHOT_EXECUTION").unwrap_or_default();
            let mut pick = pick.split(',');
            st.panel = match pick.next().unwrap_or("") {
                "running" => Panel::Running,
                "history" => Panel::History,
                "explorer" => Panel::Explorer,
                "preview" => Panel::Preview,
                "reference" => Panel::Reference,
                "settings" => Panel::Settings,
                _ => Panel::Console,
            };
            sel = pick.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            st.inspect = 2;
            let panel = st.panel;
            let luau = saved.scripts.iter().position(|s| s.language == LUAU && s.target == STANDALONE).unwrap_or(0);
            for i in [0, luau] {
                execute(&saved, i, &mut st);
            }
            st.panel = panel;
            emulation::watch();
            emulation::inspect(2);
            if let Some(a) = saved.scripts.get(sel).and_then(|s| adapters::adapter(&s.target)) {
                adapters::link(a, &saved.settings);
            }
            for lang in exec::languages() {
                exec::runtime(&lang.id);
            }
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
        let before = saved.clone();
        let api = emulation::api();
        let hwnd = self.hwnd.load(Ordering::Relaxed);
        exec::tick();
        emulation::allow_input(saved.settings.allows(PERMIT_INPUT));
        let world_state = emulation::state();
        let mut preview_shown = false;

        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Execution", cfg);
            egui::ScrollArea::vertical().id_salt("exec-page").auto_shrink([false, false]).show(ui, |ui| {
                sel = sel.min(saved.scripts.len().saturating_sub(1));
                let current = saved.scripts.get(sel).cloned();
                let run = current.as_ref().and_then(exec::run_of);
                let running = run.as_ref().is_some_and(|r| r.running());
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(current.is_some(), primary_button("▶ Execute")).on_hover_text("Runs the selected script on its target").clicked() {
                        execute(&saved, sel, &mut st);
                    }
                    if ui.add_enabled(running, ghost_button("Stop")).on_hover_text("Ends the script, even one stuck in a loop").clicked() {
                        if let Some(r) = &run {
                            r.job.stop();
                        }
                    }
                    if ui.add_enabled(running, ghost_button("Restart")).on_hover_text("Stops it, then runs the script as it is now").clicked() {
                        execute(&saved, sel, &mut st);
                    }
                    if let Some(r) = run.as_ref().filter(|r| r.running() && r.job.can_pause()) {
                        let paused = r.job.state() == State::Paused;
                        if ui.add(ghost_button(if paused { "Resume" } else { "Pause" })).on_hover_text("Freezes the script and its clock").clicked() {
                            r.job.set_paused(!paused);
                        }
                    }
                    match &run {
                        Some(r) => {
                            let (label, color) = match r.job.ended() {
                                None if r.job.state() == State::Paused => ("Paused".to_string(), pal().face_y),
                                None => (format!("Running · {}", duration(r.seconds())), pal().teal),
                                Some((_, outcome, _)) => (outcome.label().to_string(), if outcome == exec::Outcome::Finished { pal().muted } else { pal().face_y }),
                            };
                            ui.label(RichText::new(label).color(color).family(semibold()));
                        }
                        None => {
                            ui.label(RichText::new("Not run yet").color(pal().faint).family(semibold()));
                        }
                    }
                    ui.separator();
                    ui.menu_button("+ New", |ui| {
                        ui.set_min_width(230.0);
                        let mut made: Option<ExecScript> = None;
                        let mut add = |ui: &mut egui::Ui, label: &str, hint: &str, script: ExecScript| {
                            if ui.button(label).on_hover_text(hint).clicked() {
                                made = Some(script);
                                ui.close_menu();
                            }
                        };
                        for lang in exec::languages() {
                            let Some(first) = exec::targets(&lang.id).into_iter().next() else { continue };
                            let name = lang.name.replace(|c: char| !c.is_ascii_alphanumeric(), "");
                            add(ui, &lang.name, &lang.about, ExecScript { name, language: lang.id.clone(), target: first.id, kind: ScriptKind::Script, code: lang.starter.clone(), enabled: true });
                            if lang.id == LUAU {
                                for kind in ScriptKind::ALL {
                                    add(ui, &format!("    Roblox {}", kind.label()), &format!("For the Roblox simulation; lives in {}", kind.home()), ExecScript { name: kind.label().to_string(), language: LUAU.into(), target: SIMULATION.into(), kind, code: starter(kind).into(), enabled: true });
                                }
                            }
                        }
                        if let Some(mut script) = made {
                            script.name = unique(&saved.scripts, &script.name);
                            saved.scripts.push(script);
                            sel = saved.scripts.len() - 1;
                        }
                    });
                    if ui.add(ghost_button("Import file…")).on_hover_text("The language is picked from the file's extension").clicked() {
                        if let Some(path) = crate::platform::open_script_dialog(hwnd) {
                            match std::fs::read(&path) {
                                Ok(bytes) => {
                                    let code = String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').replace("\r\n", "\n");
                                    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Imported".into());
                                    let ext = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                                    let language = exec::language_for_extension(&ext).map_or(LUAU, |l| l.id.as_str());
                                    let lower = path.to_string_lossy().to_ascii_lowercase();
                                    let roblox = language == LUAU && (code.contains("game:") || code.contains("game.") || code.contains("workspace") || code.contains("script."));
                                    let kind = if !roblox {
                                        ScriptKind::Script
                                    } else if lower.contains(".client.") || code.contains("LocalPlayer") {
                                        ScriptKind::LocalScript
                                    } else if !lower.contains(".server.") && code.trim_end().lines().last().is_some_and(|l| l.trim_start().starts_with("return ")) {
                                        ScriptKind::ModuleScript
                                    } else {
                                        ScriptKind::Script
                                    };
                                    let mut script = ExecScript { name: unique(&saved.scripts, &stem), language: language.into(), target: if roblox { SIMULATION.into() } else { STANDALONE.into() }, kind, code, enabled: true };
                                    settle_target(&mut script);
                                    saved.scripts.push(script);
                                    sel = saved.scripts.len() - 1;
                                }
                                Err(e) => self.notify(format!("Could not read the file: {e}"), true),
                            }
                        }
                    }
                    if ui.add(ghost_button("Paste as new")).on_hover_text("Makes a Luau script from what you've copied; change its language afterwards if it is something else").clicked() {
                        if let Some(text) = crate::platform::clipboard_text() {
                            let code = text.replace("\r\n", "\n");
                            if !code.trim().is_empty() {
                                let roblox = code.contains("game:") || code.contains("game.") || code.contains("workspace");
                                let kind = if roblox && code.contains("LocalPlayer") { ScriptKind::LocalScript } else { ScriptKind::Script };
                                saved.scripts.push(ExecScript { name: unique(&saved.scripts, if roblox { kind.label() } else { "Pasted" }), language: LUAU.into(), target: if roblox { SIMULATION.into() } else { STANDALONE.into() }, kind, code, enabled: true });
                                sel = saved.scripts.len() - 1;
                            }
                        }
                    }
                    ui.menu_button("Library", |ui| {
                        ui.set_min_width(330.0);
                        for e in EXAMPLES {
                            let class = exec::target(e.language, e.target).map(|t| t.class);
                            ui.horizontal(|ui| {
                                if ui.add(egui::Button::new(RichText::new(e.name).family(semibold())).fill(Color32::TRANSPARENT)).on_hover_text(e.about).clicked() {
                                    saved.scripts.push(ExecScript { name: unique(&saved.scripts, &e.name.replace(|c: char| !c.is_ascii_alphanumeric(), "")), language: e.language.into(), target: e.target.into(), kind: e.kind, code: e.code.into(), enabled: true });
                                    sel = saved.scripts.len() - 1;
                                    ui.close_menu();
                                }
                                if let Some(class) = class {
                                    ui.label(RichText::new(class.label()).size(11.0).color(class_color(class)));
                                }
                            });
                        }
                    });
                });
                ui.add_space(4.0);
                ui.label(RichText::new(INTRO).size(12.0).color(pal().muted));
                ui.add_space(10.0);

                if saved.scripts.is_empty() {
                    ui.label(RichText::new("No scripts yet. Make one with + New, import a file, or take one from the Library.").color(pal().faint));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for (i, s) in saved.scripts.iter().enumerate() {
                            let on = i == sel;
                            let live = exec::run_of(s).is_some_and(|r| r.running()) && (s.target != SIMULATION || s.enabled);
                            let color = if !s.enabled && s.target == SIMULATION {
                                pal().faint
                            } else if on {
                                pal().text
                            } else {
                                pal().muted
                            };
                            let mut job = LayoutJob::default();
                            if live {
                                job.append("● ", 0.0, TextFormat { font_id: FontId::proportional(11.0), color: pal().teal, ..Default::default() });
                            }
                            job.append(&tag(s), 0.0, TextFormat { font_id: FontId::monospace(10.5), color: pal().faint, ..Default::default() });
                            job.append(&s.name, 7.0, TextFormat { font_id: FontId::proportional(13.5), color, ..Default::default() });
                            let b = egui::Button::new(job)
                                .min_size(vec2(0.0, CTL_H))
                                .fill(if on { pal().accent_dim } else { Color32::TRANSPARENT })
                                .stroke(Stroke::new(1.0_f32, if on { pal().accent } else { pal().border }))
                                .rounding(Rounding::same(7.0));
                            let hint = format!("{} · {}", exec::language(&s.language).map_or(s.language.as_str(), |l| l.name.as_str()), exec::target(&s.language, &s.target).map_or_else(|| s.target.clone(), |t| t.name));
                            if ui.add(b).on_hover_text(hint).clicked() {
                                sel = i;
                                st.suggest = Suggest::default();
                            }
                        }
                    });
                    ui.add_space(8.0);
                    let mut delete = false;
                    let mut allow: Option<String> = None;
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Name");
                            let old = saved.scripts[sel].name.clone();
                            let r = ui.add(egui::TextEdit::singleline(&mut saved.scripts[sel].name).desired_width(170.0));
                            if r.lost_focus() && (saved.scripts[sel].name.trim().is_empty() || saved.scripts.iter().filter(|s| s.name == saved.scripts[sel].name).count() > 1) {
                                saved.scripts[sel].name = old;
                            }
                            // A label and its box go to the next row together, never apart.
                            if ui.max_rect().right() - ui.cursor().left() < 230.0 {
                                ui.end_row();
                            }
                            ui.label("Language");
                            let lang_name = exec::language(&saved.scripts[sel].language).map_or_else(|| format!("{} (not installed)", saved.scripts[sel].language), |l| l.name.clone());
                            egui::ComboBox::from_id_salt("exec-language").width(150.0).selected_text(lang_name).show_ui(ui, |ui| {
                                for lang in exec::languages() {
                                    if ui.selectable_label(saved.scripts[sel].language == lang.id, &lang.name).on_hover_text(&lang.about).clicked() && saved.scripts[sel].language != lang.id {
                                        saved.scripts[sel].language = lang.id.clone();
                                        settle_target(&mut saved.scripts[sel]);
                                        st.refusal = None;
                                    }
                                }
                            });
                            if ui.max_rect().right() - ui.cursor().left() < 330.0 {
                                ui.end_row();
                            }
                            ui.label("Runs on");
                            let targets = exec::targets(&saved.scripts[sel].language);
                            let target_name = targets.iter().find(|t| t.id == saved.scripts[sel].target).map_or_else(|| "Pick a target".to_string(), |t| t.name.clone());
                            egui::ComboBox::from_id_salt("exec-target").width(250.0).selected_text(target_name).show_ui(ui, |ui| {
                                for t in &targets {
                                    ui.horizontal(|ui| {
                                        if ui.selectable_label(saved.scripts[sel].target == t.id, &t.name).on_hover_text(t.class.about()).clicked() {
                                            saved.scripts[sel].target = t.id.clone();
                                            st.refusal = None;
                                        }
                                        ui.label(RichText::new(t.class.label()).size(11.0).color(class_color(t.class)));
                                    });
                                }
                            });
                            if ui.add(ghost_button("Delete")).clicked() {
                                delete = true;
                            }
                        });
                        settle_target(&mut saved.scripts[sel]);
                        ui.add_space(4.0);
                        target_status(ui, &mut saved, sel, &mut st);
                        if let Some((_, refusal)) = st.refusal.clone().filter(|(name, _)| *name == saved.scripts[sel].name) {
                            ui.add_space(6.0);
                            let (title, color) = match &refusal {
                                Refusal::Permission { .. } => ("This needs your permission", pal().face_y),
                                Refusal::Compatibility(_) => ("It cannot run there", pal().danger),
                                Refusal::Failed(_) => ("It could not be started", pal().danger),
                            };
                            egui::Frame::none().fill(color.gamma_multiply(0.1)).stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.7))).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::same(10.0)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(title).color(color).family(semibold()));
                                ui.label(RichText::new(refusal.text()).size(12.5));
                                ui.horizontal(|ui| {
                                    if let Refusal::Permission { id, .. } = &refusal {
                                        if ui.add(primary_button("Allow and run")).on_hover_text("Remembered until you take it back under Settings").clicked() {
                                            allow = Some(id.clone());
                                        }
                                    }
                                    if ui.add(ghost_button("Dismiss")).clicked() {
                                        st.refusal = None;
                                    }
                                });
                            });
                        }
                        ui.add_space(6.0);
                        self.execution_editor(ui, &mut saved.scripts[sel], &mut st, api);
                        if let Some(r) = exec::run_of(&saved.scripts[sel]).filter(|r| r.target.id != SIMULATION) {
                            let found = r.diagnostics();
                            for d in found.iter().skip(found.len().saturating_sub(3)) {
                                let line = d.line.map_or(String::new(), |n| format!("line {n}: "));
                                ui.label(RichText::new(format!("Last run · {line}{}", d.text)).size(12.5).color(pal().danger));
                            }
                        }
                    });
                    if let Some(id) = allow {
                        saved.settings.permissions.insert(id);
                        execute(&saved, sel, &mut st);
                    }
                    if delete {
                        if let Some(r) = exec::run_of(&saved.scripts[sel]).filter(|r| r.running() && r.target.id != SIMULATION) {
                            r.job.stop();
                        }
                        saved.scripts.remove(sel);
                        sel = sel.saturating_sub(1);
                        st.suggest = Suggest::default();
                        st.refusal = None;
                    }
                }

                ui.add_space(10.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let active = exec::active().len();
                    let running_label = if active > 0 { format!("Running ({active})") } else { "Running".to_string() };
                    segmented(ui, &mut st.panel, &[(Panel::Console, "Console"), (Panel::Running, running_label.as_str()), (Panel::History, "History"), (Panel::Explorer, "Explorer"), (Panel::Preview, "Preview"), (Panel::Reference, "Reference"), (Panel::Settings, "Settings")]);
                    ui.add_space(8.0);
                    match st.panel {
                        Panel::Console => {
                            let shown = st.console_run.and_then(exec::run).or_else(|| saved.scripts.get(sel).and_then(exec::run_of));
                            console_panel(ui, &mut st, shown);
                        }
                        Panel::Running => running_panel(ui, &mut st, &saved),
                        Panel::History => history_panel(ui),
                        Panel::Explorer => emulation_explorer(ui, &mut st, world_state),
                        Panel::Preview => {
                            preview_shown = true;
                            emulation_preview(ui, &mut st, world_state, hwnd);
                        }
                        Panel::Reference => reference_panel(ui, &mut st, saved.scripts.get(sel), api),
                        Panel::Settings => settings_panel(ui, &mut saved),
                    }
                });
            });
        });

        if !preview_shown {
            st.preview_focus = false;
            emulation::clear_preview(hwnd);
        }
        let wait = if exec::active().is_empty() {
            // Connection and runtime checks finish in the background.
            700
        } else if preview_shown {
            33
        } else {
            120
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(wait));
        if saved != before && !snapshot {
            if let Err(e) = exec::save(&saved) {
                self.notify(format!("Could not save the scripts: {e}"), true);
            }
        }
        ctx.data_mut(|d| {
            d.insert_temp(saved_id, saved);
            d.insert_temp(sel_id, sel);
            d.insert_temp(state_id, st);
        });
    }

    /// The code editor: colours for the script's language, suggestions (Tab takes one), and for
    /// Luau a syntax check as you type.
    fn execution_editor(&mut self, ui: &mut egui::Ui, script: &mut ExecScript, st: &mut PageState, api: &'static Api) {
        let lang = exec::language(&script.language);
        let is_luau = script.language == LUAU;
        let roblox = is_luau && script.target != STANDALONE;
        let game_only = exec::runtime(&script.language) == Runtime::GameOnly;
        let code = &mut script.code;
        let id = ui.make_persistent_id("exec-editor");
        let focused = ui.memory(|m| m.has_focus(id));
        let mut accept: Option<String> = None;
        if focused && !st.suggest.items.is_empty() {
            let n = st.suggest.items.len();
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
                    accept = Some(st.suggest.items[st.suggest.picked.min(n - 1)].clone());
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    st.suggest.picked = (st.suggest.picked + 1) % n;
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    st.suggest.picked = (st.suggest.picked + n - 1) % n;
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                    st.dismissed = Some((st.suggest.start, code.get(st.suggest.start..st.suggest.end).unwrap_or("").to_string()));
                    st.suggest = Suggest::default();
                }
            });
        }
        let take = |code: &mut String, s: &Suggest, item: &str, ctx: &egui::Context| {
            if s.end <= code.len() && code.is_char_boundary(s.start) && code.is_char_boundary(s.end) {
                code.replace_range(s.start..s.end, item);
                let at = code[..s.start + item.len()].chars().count();
                if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at))));
                    state.store(ctx, id);
                }
            }
        };
        if let Some(item) = accept.take() {
            let s = std::mem::take(&mut st.suggest);
            take(code, &s, &item, ui.ctx());
        }

        let mut layouter = |ui: &egui::Ui, text: &str, wrap: f32| {
            let mut job = highlight(text, lang, api);
            job.wrap.max_width = wrap;
            ui.fonts(|f| f.layout_job(job))
        };
        let hint = match lang {
            Some(l) => format!("Write or paste {} here", l.name),
            None => "Write or paste a script here".to_string(),
        };
        let output = egui::ScrollArea::vertical()
            .id_salt("exec-code")
            .max_height(400.0)
            .show(ui, |ui| egui::TextEdit::multiline(code).id(id).code_editor().desired_rows(18).desired_width(f32::INFINITY).hint_text(hint).layouter(&mut layouter).show(ui))
            .inner;

        // Suggestions for the word at the cursor.
        let mut clicked: Option<String> = None;
        if output.response.has_focus() {
            if let Some(range) = output.cursor_range.filter(|r| r.primary.ccursor == r.secondary.ccursor) {
                let chars = range.primary.ccursor.index;
                let byte = code.char_indices().nth(chars).map_or(code.len(), |(i, _)| i);
                let mut next = match lang {
                    Some(l) if !is_luau => suggest_generic(code, byte, l),
                    _ => suggest(code, byte, api, roblox),
                };
                let word = code.get(next.start..next.end).unwrap_or("").to_string();
                if st.dismissed.as_ref() == Some(&(next.start, word)) {
                    next = Suggest::default();
                } else if st.dismissed.is_some() && !next.items.is_empty() {
                    st.dismissed = None;
                }
                if next.items == st.suggest.items {
                    next.picked = st.suggest.picked;
                }
                st.suggest = next;
                if !st.suggest.items.is_empty() {
                    let at = output.galley_pos + output.galley.pos_from_cursor(&range.primary).left_bottom().to_vec2();
                    egui::Area::new(id.with("suggest")).order(egui::Order::Foreground).fixed_pos(at + vec2(0.0, 4.0)).show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.set_max_width(320.0);
                            let first = st.suggest.picked.saturating_sub(4).min(st.suggest.items.len().saturating_sub(9));
                            for (i, item) in st.suggest.items.iter().enumerate().skip(first).take(9) {
                                let on = i == st.suggest.picked;
                                let text = RichText::new(item).monospace().size(12.5).color(if on { pal().text } else { pal().muted });
                                if ui.add(egui::Button::new(text).fill(if on { pal().accent_dim } else { Color32::TRANSPARENT }).frame(on)).clicked() {
                                    clicked = Some(item.clone());
                                }
                            }
                            ui.label(RichText::new("Tab to take it, Esc to close").size(11.0).color(pal().faint));
                        });
                    });
                }
            }
        } else if !ui.ctx().is_pointer_over_area() || ui.input(|i| i.pointer.any_pressed()) {
            st.suggest = Suggest::default();
        }
        if let Some(item) = clicked {
            let s = std::mem::take(&mut st.suggest);
            take(code, &s, &item, ui.ctx());
            ui.memory_mut(|m| m.request_focus(id));
        }

        let lines = code.lines().count().max(1);
        if is_luau {
            match emulation::check(code) {
                Some((line, message)) => {
                    ui.label(RichText::new(format!("Line {line}: {message}")).size(12.5).color(pal().danger));
                }
                None => {
                    ui.label(RichText::new(format!("No syntax errors · {lines} lines")).size(12.0).color(pal().faint));
                }
            }
        } else {
            let who = if game_only { "the game" } else { "its interpreter" };
            ui.label(RichText::new(format!("{lines} lines · {who} checks the syntax when it runs")).size(12.0).color(pal().faint));
        }
    }
}

fn dot(ui: &mut egui::Ui, color: Color32, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new("●").size(11.0).color(color));
        ui.label(RichText::new(text).size(12.5));
    });
}

/// Under the selectors: what kind of place the target is, whether it can be reached right now,
/// and for a game the settings to reach it.
fn target_status(ui: &mut egui::Ui, saved: &mut Saved, sel: usize, st: &mut PageState) {
    let script = saved.scripts[sel].clone();
    let Some(target) = exec::target(&script.language, &script.target) else { return };
    ui.horizontal_wrapped(|ui| {
        badge(ui, target.class);
        ui.label(RichText::new(target.class.about()).size(12.0).color(pal().muted));
    });
    if target.id == SIMULATION {
        ui.horizontal(|ui| {
            let mut kind = saved.scripts[sel].kind;
            if segmented(ui, &mut kind, &[(ScriptKind::Script, "Script"), (ScriptKind::LocalScript, "LocalScript"), (ScriptKind::ModuleScript, "ModuleScript")]) {
                saved.scripts[sel].kind = kind;
            }
            toggle(ui, &mut saved.scripts[sel].enabled).on_hover_text("Switched-off scripts are left out of the simulated world");
            ui.label(RichText::new("In the world").color(pal().muted));
        });
        let together = saved.scripts.iter().filter(|s| s.language == LUAU && s.target == SIMULATION && s.enabled).count();
        dot(ui, pal().teal, &format!("Connection: none needed. Execute starts the simulated world with every simulation script that is switched on ({together} now). This one lives in {}.{}", script.kind.home(), script.name));
        return;
    }
    if target.id == STANDALONE {
        match exec::runtime(&script.language) {
            Runtime::Builtin => dot(ui, pal().teal, "Runtime: Luau, built into Padloom. Ready."),
            Runtime::Found { exe, version, .. } => dot(ui, pal().teal, &format!("Runtime: {version}, at {}. Ready.", exe.display())),
            Runtime::Checking => dot(ui, pal().muted, "Runtime: looking for it on this PC…"),
            Runtime::Missing | Runtime::GameOnly => {
                let name = exec::language(&script.language).map_or(script.language.as_str(), |l| l.name.as_str());
                dot(ui, pal().danger, &format!("Runtime: {name} is not installed on this PC, so this script cannot run here. Install it, then press Look again under Settings."));
            }
        }
        return;
    }
    let Some(a) = adapters::adapter(&target.id) else { return };
    let found = match (adapters::installed(a), adapters::running(a)) {
        (_, true) => format!("{} is running on this PC.", a.game),
        (Some(path), false) => format!("{} is installed ({path}) but not running on this PC.", a.game),
        (None, false) => format!("{} was not found on this PC. A server on another machine works too.", a.game),
    };
    ui.label(RichText::new(found).size(12.0).color(pal().muted));
    match adapters::link(a, &saved.settings) {
        adapters::Link::Connected(t) => dot(ui, pal().teal, &format!("Connected: {t}")),
        adapters::Link::Ready(t) => dot(ui, pal().teal, &format!("Ready: {t}")),
        adapters::Link::Checking => dot(ui, pal().muted, "Checking the connection…"),
        adapters::Link::NotConfigured(t) => dot(ui, pal().face_y, &format!("Not set up: {t}")),
        adapters::Link::Failed(t) => dot(ui, pal().danger, &format!("Not connected: {t}")),
        adapters::Link::Unavailable(t) => dot(ui, pal().danger, &format!("No integration: {t}")),
    }
    if a.kind == "unavailable" {
        return;
    }
    let mut c = adapters::connection(a, &saved.settings);
    let before = c.clone();
    ui.horizontal_wrapped(|ui| {
        let typed = st.typed_secret.entry(a.id.clone()).or_default();
        if a.kind == "rcon" {
            ui.label("Host");
            ui.add(egui::TextEdit::singleline(&mut c.host).desired_width(130.0));
            ui.label("Port");
            ui.add(egui::DragValue::new(&mut c.port).range(1..=65535).speed(1.0));
            ui.label("RCON password");
        } else {
            ui.label("Universe ID");
            ui.add(egui::TextEdit::singleline(&mut c.universe).desired_width(110.0));
            ui.label("Place ID");
            ui.add(egui::TextEdit::singleline(&mut c.place).desired_width(110.0));
            ui.label("API key");
        }
        let hint = if c.secret.is_empty() { "not set" } else { "saved (type to replace)" };
        if ui.add(egui::TextEdit::singleline(typed).password(true).desired_width(170.0).hint_text(hint)).changed() && !typed.is_empty() {
            c.set_secret(typed);
        }
        if !c.secret.is_empty() && ui.add(ghost_button("Forget")).on_hover_text("Removes the saved password or key").clicked() {
            c.secret.clear();
            typed.clear();
        }
    });
    if c != before {
        saved.settings.connections.insert(a.id.clone(), c);
    }
    egui::CollapsingHeader::new(RichText::new("How to set this up").size(12.5)).id_salt(("exec-setup", &a.id)).show(ui, |ui| {
        ui.label(RichText::new(&a.setup).size(12.5));
        ui.label(RichText::new("The password or key is stored encrypted for your Windows account, and is only ever sent to the server you enter here.").size(12.0).color(pal().muted));
    });
}

fn console_panel(ui: &mut egui::Ui, st: &mut PageState, run: Option<Arc<exec::Run>>) {
    let lines = run.as_ref().map(|r| r.job.log(0).0).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        match &run {
            Some(r) => {
                ui.label(RichText::new(&r.title).family(semibold()));
                badge(ui, r.target.class);
                ui.label(RichText::new(&r.target.name).size(12.0).color(pal().muted));
                let state = match r.job.ended() {
                    None => format!("running · {}", duration(r.seconds())),
                    Some((_, outcome, detail)) => format!("{} after {}{}", outcome.label().to_lowercase(), duration(r.seconds()), if detail.is_empty() { String::new() } else { format!(" · {detail}") }),
                };
                ui.label(RichText::new(state).size(12.0).color(pal().muted));
                if st.console_run.is_some() && ui.add(ghost_button("Follow selected script")).clicked() {
                    st.console_run = None;
                }
            }
            None => {
                ui.label(RichText::new("The selected script has not run yet").color(pal().faint));
            }
        }
        if ui.add(ghost_button("Clear console")).clicked() {
            if let Some(r) = &run {
                r.job.clear_log();
            }
        }
        if ui.add(ghost_button("Copy")).clicked() {
            let text = lines.iter().map(|l| format!("{:8.2}  {}", l.time, l.text)).collect::<Vec<_>>().join("\n");
            ui.ctx().copy_text(text);
        }
    });
    ui.horizontal(|ui| {
        segmented(ui, &mut st.filter, &[(Filter::All, "All"), (Filter::Warnings, "Warnings"), (Filter::Errors, "Errors")]);
        let errors = lines.iter().filter(|l| l.level == Level::Error).count();
        let warnings = lines.iter().filter(|l| l.level == Level::Warn).count();
        ui.label(RichText::new(format!("{} lines · {warnings} warnings · {errors} errors", lines.len())).size(12.0).color(pal().muted));
    });
    ui.add_space(6.0);
    // One row per text line, so error traces keep their shape.
    let rows: Vec<(f64, Level, &str, bool)> = lines
        .iter()
        .filter(|l| match st.filter {
            Filter::All => true,
            Filter::Warnings => l.level != Level::Info,
            Filter::Errors => l.level == Level::Error,
        })
        .flat_map(|l| l.text.split('\n').enumerate().map(move |(i, t)| (l.time as f64, l.level, t, i == 0)))
        .collect();
    let row_h = ui.fonts(|f| f.row_height(&FontId::monospace(12.0)));
    egui::Frame::none().fill(pal().inset).rounding(Rounding::same(7.0)).inner_margin(egui::Margin::same(8.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::both().id_salt("exec-log").max_height(220.0).min_scrolled_height(220.0).auto_shrink([false, false]).stick_to_bottom(true).show_rows(ui, row_h, rows.len(), |ui, range| {
            for (time, level, text, first) in &rows[range] {
                let stamp = if *first { format!("{time:7.2}  ") } else { " ".repeat(9) };
                let font = FontId::monospace(12.0);
                let mut job = LayoutJob::default();
                job.append(&stamp, 0.0, TextFormat { font_id: font.clone(), color: pal().faint, ..Default::default() });
                job.append(text, 0.0, TextFormat { font_id: font, color: level_color(*level), ..Default::default() });
                ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
            }
            if rows.is_empty() {
                ui.label(RichText::new(if run.is_none() { "Press Execute: what the script prints, its warnings and its errors show up here." } else { "Nothing printed." }).size(12.0).color(pal().faint));
            }
        });
    });
    let Some(r) = run.filter(|r| r.job.takes_commands()) else { return };
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let live = r.running();
        ui.label(RichText::new(">").monospace().color(pal().accent));
        let hint = if live { "Run a line of Luau inside the running script, e.g. print(1 + 1)" } else { "Command bar: the script is not running" };
        let field = ui.add_enabled(live, egui::TextEdit::singleline(&mut st.command).font(egui::TextStyle::Monospace).desired_width(ui.available_width() - 70.0).hint_text(hint));
        if field.has_focus() && ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            if let Some(last) = st.history.last() {
                st.command = last.clone();
            }
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.add_enabled(live, ghost_button("Run")).clicked() || enter) && live && !st.command.trim().is_empty() {
            r.job.command(st.command.clone());
            st.history.push(std::mem::take(&mut st.command));
            field.request_focus();
        }
    });
}

/// The active script manager: everything running now and what finished recently.
fn running_panel(ui: &mut egui::Ui, st: &mut PageState, saved: &Saved) {
    let runs = exec::runs();
    ui.horizontal(|ui| {
        let active = runs.iter().filter(|r| r.running()).count();
        ui.label(RichText::new(format!("{active} running · {} ended", runs.len() - active)).size(12.0).color(pal().muted));
        if ui.add_enabled(active > 0, ghost_button("Stop all")).clicked() {
            exec::stop_all();
        }
        if ui.add_enabled(runs.len() > active, ghost_button("Remove ended")).clicked() {
            exec::forget_finished();
        }
    });
    ui.add_space(6.0);
    if runs.is_empty() {
        ui.label(RichText::new("Nothing is running. Scripts you execute are listed here; several can run at the same time.").size(12.0).color(pal().faint));
        return;
    }
    egui::ScrollArea::vertical().id_salt("exec-running").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        for r in runs.iter().rev() {
            egui::Frame::none().fill(pal().row).rounding(Rounding::same(7.0)).inner_margin(egui::Margin::symmetric(10.0, 6.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let ended = r.job.ended();
                    let (mark, color) = match &ended {
                        None if r.job.state() == State::Paused => ("Paused", pal().face_y),
                        None => ("Running", pal().teal),
                        Some((_, exec::Outcome::Finished, _)) => ("Finished", pal().muted),
                        Some((_, outcome, _)) => (outcome.label(), pal().face_y),
                    };
                    ui.label(RichText::new(&r.title).family(semibold()));
                    badge(ui, r.target.class);
                    ui.label(RichText::new(format!("{} · {}", exec::language(&r.language).map_or(r.language.as_str(), |l| l.name.as_str()), r.target.name)).size(12.0).color(pal().muted));
                    ui.label(RichText::new(mark).size(12.0).color(color).family(semibold()));
                    let detail = ended.as_ref().map(|e| e.2.as_str()).filter(|d| !d.is_empty()).map_or(String::new(), |d| format!(" · {d}"));
                    ui.label(RichText::new(format!("{}{detail}", duration(r.seconds()))).size(12.0).color(pal().muted));
                    if ended.is_none() {
                        if ui.add(ghost_button("Stop")).clicked() {
                            r.job.stop();
                        }
                        if r.job.can_pause() {
                            let paused = r.job.state() == State::Paused;
                            if ui.add(ghost_button(if paused { "Resume" } else { "Pause" })).clicked() {
                                r.job.set_paused(!paused);
                            }
                        }
                    }
                    if ui.add(ghost_button("Restart")).on_hover_text("Runs it again as it was started").clicked() {
                        // The scripts as they are now, so the simulation gets every one of them.
                        match exec::execute(&r.script, &saved.scripts, &saved.settings) {
                            Ok(_) => st.console_run = None,
                            Err(refusal) => st.refusal = Some((r.script.name.clone(), refusal)),
                        }
                    }
                    if ui.add(ghost_button("Console")).on_hover_text("Shows this run's output").clicked() {
                        st.console_run = Some(r.id);
                        st.panel = Panel::Console;
                    }
                });
            });
            ui.add_space(3.0);
        }
    });
}

fn history_panel(ui: &mut egui::Ui) {
    let past = exec::history();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("The last {} runs, newest first. Kept between sessions.", past.len())).size(12.0).color(pal().muted));
        if ui.add_enabled(!past.is_empty(), ghost_button("Clear history")).clicked() {
            exec::clear_history();
        }
    });
    ui.add_space(6.0);
    if past.is_empty() {
        ui.label(RichText::new("No runs yet.").size(12.0).color(pal().faint));
        return;
    }
    egui::ScrollArea::both().id_salt("exec-history").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("exec-history-grid").num_columns(6).striped(true).spacing(vec2(16.0, 5.0)).show(ui, |ui| {
            for head in ["When", "Script", "Language", "Ran on", "Took", "Result"] {
                ui.label(RichText::new(head).size(11.5).color(pal().faint));
            }
            ui.end_row();
            for p in &past {
                ui.label(RichText::new(ago(p.started_ms)).size(12.0).color(pal().muted));
                ui.label(RichText::new(&p.script).size(12.5));
                ui.label(RichText::new(&p.language).size(12.0).color(pal().muted));
                ui.label(RichText::new(format!("{} ({})", p.target, p.class)).size(12.0).color(pal().muted));
                ui.label(RichText::new(duration(p.seconds)).size(12.0).color(pal().muted));
                let color = match p.outcome.as_str() {
                    "Finished" => pal().teal,
                    "Stopped" => pal().muted,
                    _ => pal().danger,
                };
                ui.label(RichText::new(if p.detail.is_empty() { p.outcome.clone() } else { format!("{} · {}", p.outcome, p.detail) }).size(12.0).color(color));
                ui.end_row();
            }
        });
    });
}

fn emulation_explorer(ui: &mut egui::Ui, st: &mut PageState, run_state: State) {
    if run_state == State::Idle {
        ui.label(RichText::new("Press Run to see the world's Instances here, live.").size(12.0).color(pal().faint));
        return;
    }
    emulation::watch();
    let explorer = emulation::explorer();
    let rows: Vec<(usize, i64, &str, &str)> = explorer
        .lines()
        .filter_map(|l| {
            let mut p = l.splitn(4, '\t');
            Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?, p.next()?))
        })
        .collect();
    let stats = emulation::stats();
    ui.horizontal_wrapped(|ui| {
        for line in stats.lines() {
            if let Some((k, v)) = line.split_once('\t') {
                ui.label(RichText::new(format!("{k}: ")).size(12.0).color(pal().muted));
                ui.label(RichText::new(v).size(12.0).family(semibold()));
                ui.add_space(8.0);
            }
        }
    });
    ui.add_space(6.0);
    let row_h = 20.0;
    ui.columns(2, |cols| {
        egui::ScrollArea::vertical().id_salt("emu-tree").max_height(300.0).auto_shrink([false, false]).show_rows(&mut cols[0], row_h, rows.len(), |ui, range| {
            for (depth, id, class, name) in &rows[range] {
                ui.horizontal(|ui| {
                    ui.add_space(*depth as f32 * 14.0);
                    let on = *id == st.inspect;
                    let text = RichText::new(*name).size(12.5).color(if on { pal().text } else { pal().muted });
                    if ui.add(egui::Button::new(text).fill(if on { pal().accent_dim } else { Color32::TRANSPARENT }).frame(on).min_size(vec2(0.0, row_h - 2.0))).clicked() {
                        st.inspect = *id;
                    }
                    if class != name {
                        ui.label(RichText::new(*class).size(11.0).color(pal().faint));
                    }
                });
            }
        });
        emulation::inspect(st.inspect);
        let ui = &mut cols[1];
        let properties = emulation::properties();
        if st.inspect == 0 || properties.is_empty() {
            ui.label(RichText::new("Pick an Instance to see its properties, attributes and tags.").size(12.0).color(pal().faint));
        } else {
            egui::ScrollArea::vertical().id_salt("emu-props").max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("emu-prop-grid").num_columns(2).striped(true).spacing(vec2(12.0, 3.0)).show(ui, |ui| {
                    for line in properties.lines() {
                        if let Some((k, v)) = line.split_once('\t') {
                            ui.label(RichText::new(k).size(12.0).color(pal().muted));
                            ui.label(RichText::new(v).size(12.0).monospace());
                            ui.end_row();
                        }
                    }
                });
            });
        }
    });
}
fn emulation_preview(ui: &mut egui::Ui, st: &mut PageState, run_state: State, hwnd: isize) {
    emulation::watch();
    let frame = emulation::frame();
    let aspect = if frame.size[0] > 1.0 && frame.size[1] > 1.0 { frame.size[1] / frame.size[0] } else { 9.0 / 16.0 };
    let width = ui.available_width();
    let height = (width * aspect.clamp(0.3, 1.0)).min(460.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
    if response.clicked() {
        st.preview_focus = true;
        response.request_focus();
    } else if ui.input(|i| i.pointer.any_pressed()) && !response.hovered() {
        st.preview_focus = false;
    }
    if st.preview_focus {
        // Keys are for the emulated game while the preview has them, not for moving around the page.
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false }));
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) || !response.has_focus() {
            st.preview_focus = false;
        }
    }
    let ppp = ui.ctx().pixels_per_point();
    let px = |v: f32| (v * ppp).round() as i32;
    emulation::set_preview(hwnd, [px(rect.min.x), px(rect.min.y), px(rect.width()), px(rect.height())], st.preview_focus);

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, Rounding::same(7.0), Color32::from_rgb(132, 178, 222));
    if run_state == State::Idle || frame.size[0] <= 1.0 {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, if run_state == State::Idle { "Press Run to see the world" } else { "Starting…" }, FontId::proportional(14.0), Color32::from_rgb(30, 50, 70));
    } else {
        // The world is drawn for whatever window is in front; fit that picture into the panel.
        let scale = (rect.width() / frame.size[0]).min(rect.height() / frame.size[1]);
        let origin = rect.center() - vec2(frame.size[0], frame.size[1]) * scale / 2.0;
        let at = |p: [f32; 2]| origin + vec2(p[0], p[1]) * scale;
        for draw in &frame.draws {
            match draw {
                Draw::Poly { points, color } => {
                    let fill = Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]);
                    painter.add(egui::Shape::convex_polygon(points.iter().map(|p| at(*p)).collect(), fill, Stroke::NONE));
                }
                Draw::Text { pos, size, color, text, align } => {
                    let anchor = match align {
                        0 => egui::Align2::LEFT_CENTER,
                        2 => egui::Align2::RIGHT_CENTER,
                        _ => egui::Align2::CENTER_CENTER,
                    };
                    painter.text(at(*pos), anchor, text, FontId::proportional((size * scale).clamp(6.0, 64.0)), Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]));
                }
            }
        }
    }
    painter.rect_stroke(rect, Rounding::same(7.0), Stroke::new(if st.preview_focus { 2.0 } else { 1.0_f32 }, if st.preview_focus { pal().accent } else { pal().border }));
    let hint = if st.preview_focus {
        "The preview has your keys: WASD or the left stick to walk, Space to jump, hold the right mouse button (or use the right stick, or the arrow keys) to turn, I and O to zoom. Esc or a click outside gives them back."
    } else {
        "Click the preview to play in it. With a game or another window in front, the scripts read your keys, mouse and controller there instead."
    };
    ui.label(RichText::new(hint).size(12.0).color(pal().muted));
}

/// What the selected script's language and target offer, and where the limits are.
fn reference_panel(ui: &mut egui::Ui, st: &mut PageState, script: Option<&ExecScript>, api: &Api) {
    let Some(script) = script else {
        ui.label(RichText::new("Select a script to see what its language and target offer.").size(12.0).color(pal().faint));
        return;
    };
    let lang = exec::language(&script.language);
    let target = exec::target(&script.language, &script.target);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("{} on {}", lang.map_or(script.language.as_str(), |l| l.name.as_str()), target.as_ref().map_or(script.target.as_str(), |t| t.name.as_str()))).family(semibold()));
        if let Some(t) = &target {
            badge(ui, t.class);
        }
    });
    if let Some(l) = lang.filter(|_| script.target == STANDALONE) {
        ui.label(RichText::new(&l.about).size(12.5));
    }
    if script.language == LUAU && script.target == SIMULATION {
        ui.add_space(6.0);
        luau_reference(ui, st, api);
        return;
    }
    let notes: Vec<String> = if script.language == LUAU && script.target == STANDALONE {
        vec![
            "Plain Luau: the language itself, its standard libraries (math, string, table, coroutine, utf8, os, bit32, buffer, debug) and the task library (task.wait, spawn, defer, delay, cancel), plus print and warn.".into(),
            "There is no game here: game, workspace, Instance and the Roblox data types do not exist, and using them is an error. Pick the Roblox simulation target for those.".into(),
            "No files, network, other programs or code loaded from text. A task that runs longer than the limit without yielding is ended, and so is a script that asks for more memory than the limit.".into(),
            "The run ends when the script and every task it started have finished. The command bar under the console runs a line inside it while it is running.".into(),
        ]
    } else if let Some(a) = adapters::adapter(&script.target) {
        match a.kind.as_str() {
            "rcon" => vec![
                a.setup.clone(),
                "What you see in the console is what the server sent back for each command. If the server cannot be reached the run fails; nothing is simulated in its place.".into(),
                if a.whole { "The script is sent as one command of at most 4000 bytes.".into() } else { "Each line is one command of at most 4000 bytes. Stop takes effect between commands; commands already sent are not undone.".into() },
                "Tested against a stand-in server that speaks the same protocol, not against the game itself.".into(),
            ],
            "roblox-cloud" => vec![
                a.setup.clone(),
                "The console shows what the script printed on Roblox's server and the values it returned. Stop only stops waiting: Roblox offers no way to cancel a task.".into(),
                "Built from Roblox's published API and tested against a stand-in server; it has not been run against Roblox itself.".into(),
            ],
            _ => vec![a.reason.clone()],
        }
    } else {
        vec![
            "This runs as a normal program, started from a temporary folder, with the script as its file. Its standard output is the console; anything it writes to standard error shows as an error line.".into(),
            "It is not sandboxed: it has your Windows account's access. Padloom caps the memory of the program and everything it starts, can end all of it with Stop, and ends it at the time limit if you set one (Settings).".into(),
            "It cannot read the keyboard, so a script that waits for typed input sees the end of its input straight away.".into(),
        ]
    };
    ui.add_space(4.0);
    for note in notes {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("•").color(pal().accent));
            ui.label(RichText::new(note).size(12.5));
        });
    }
    ui.label(RichText::new("The full write-up is in docs/execution.md.").size(12.0).color(pal().faint));
}

fn luau_reference(ui: &mut egui::Ui, st: &mut PageState, api: &Api) {
    ui.label(RichText::new("Everything listed here is implemented and tested. Anything not listed raises an error when a script uses it, the same way a misspelt name does in Roblox.").size(12.0).color(pal().muted));
    ui.add_space(4.0);
    for note in [
        "One local play session: the server side and one client (Player1) share a single world, so a module is loaded once for both and there is no network delay or replication boundary.",
        "Physics is simple: boxes, gravity, landing and resting, touch events, raycasts against boxes. Overlap queries and collisions use each part's bounding box. No joints, slopes, friction models or character pushing parts.",
        "The engine is Luau, so type annotations, string interpolation, compound assignment, continue, buffer and the rest of the language work as they do in Roblox.",
        "No network and no assets: HttpService requests, require(assetId), teleports, purchases and product lookups fail the way they do in a Studio test. Sounds and animations keep their playing state but there is no audio or keyframe data. loadstring is off.",
        "DataStoreService saves to a file in Padloom's data folder; MemoryStoreService lasts for the session.",
        "AnimationService is not a Roblox service; use Humanoid.Animator and AnimationTrack. task.synchronize and task.desynchronize return at once because scripts always run serially.",
        "Padloom extras that send real input: VirtualInputManager, VirtualUser, and mouse1click, mouse1press, mouse1release, mouse2click, mouse2press, mouse2release, mousemoverel, mousemoveabs, mousescroll, keypress, keyrelease. They follow \"Only in games\" like the Scripts page.",
        "A task that runs for ten seconds without yielding is ended with a script timeout, and the session has a 512 MB memory cap, so a runaway script cannot freeze Padloom.",
    ] {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("•").color(pal().accent));
            ui.label(RichText::new(note).size(12.0));
        });
    }
    ui.label(RichText::new("The full write-up is in docs/execution.md.").size(12.0).color(pal().faint));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label("Find");
        ui.add(egui::TextEdit::singleline(&mut st.reference_filter).desired_width(220.0).hint_text("a name, e.g. Touched or Tween"));
    });
    let needle = st.reference_filter.trim().to_ascii_lowercase();
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("emu-ref").max_height(320.0).auto_shrink([false, false]).show(ui, |ui| {
        for (key, title) in [("services", "Services"), ("classes", "Classes you can create"), ("types", "Data types"), ("globals", "Globals and libraries"), ("enums", "Enums"), ("extensions", "Padloom input helpers")] {
            let Some(names) = api.lists.get(key) else { continue };
            let shown: Vec<&String> = names
                .iter()
                .filter(|n| {
                    let member_key = if key == "enums" { format!("Enum.{n}") } else { (*n).clone() };
                    needle.is_empty() || n.to_ascii_lowercase().contains(&needle) || api.members.get(&member_key).is_some_and(|m| m.iter().any(|x| x.to_ascii_lowercase().contains(&needle)))
                })
                .collect();
            if shown.is_empty() {
                continue;
            }
            section_title(ui, &format!("{title} ({})", shown.len()));
            for name in shown {
                let member_key = if key == "enums" { format!("Enum.{name}") } else { name.clone() };
                match api.members.get(&member_key) {
                    Some(members) if !members.is_empty() => {
                        egui::CollapsingHeader::new(RichText::new(name).monospace().size(12.5)).id_salt(("emu-ref", key, name)).default_open(!needle.is_empty() && !name.to_ascii_lowercase().contains(&needle)).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(10.0, 2.0);
                                for m in members {
                                    let hit = !needle.is_empty() && m.to_ascii_lowercase().contains(&needle);
                                    ui.label(RichText::new(m).monospace().size(12.0).color(if hit { pal().accent } else { pal().muted }));
                                }
                            });
                        });
                    }
                    _ => {
                        ui.label(RichText::new(name).monospace().size(12.5));
                    }
                }
            }
            ui.add_space(6.0);
        }
    });
}

fn settings_panel(ui: &mut egui::Ui, saved: &mut Saved) {
    ui.scope(|ui| {
        section_title(ui, "Limits");
        let s = &mut saved.settings;
        egui::Grid::new("exec-limits").num_columns(3).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
            ui.label("Memory per script");
            ui.add(egui::DragValue::new(&mut s.memory_mb).range(16..=4096).speed(8.0).suffix(" MB"));
            ui.label(RichText::new("A Luau script's own memory, or a program together with everything it starts.").size(12.0).color(pal().muted));
            ui.end_row();
            ui.label("Luau watchdog");
            ui.add(egui::DragValue::new(&mut s.luau_timeout_s).range(1..=600).speed(0.2).suffix(" s"));
            ui.label(RichText::new("How long a Luau task may run without yielding before it is ended.").size(12.0).color(pal().muted));
            ui.end_row();
            ui.label("Program time limit");
            ui.add(egui::DragValue::new(&mut s.time_limit_s).range(0..=86_400).speed(1.0).suffix(" s"));
            ui.label(RichText::new("Ends a standalone program after this long. 0 lets it run until it ends or you stop it.").size(12.0).color(pal().muted));
            ui.end_row();
        });
        ui.label(RichText::new("Limits apply to scripts started from now on.").size(12.0).color(pal().faint));

        ui.add_space(8.0);
        section_title(ui, "Permissions");
        let mut input = s.allows(PERMIT_INPUT);
        if toggle_row(ui, "Let simulated Roblox scripts send real input", "Only while this is on do VirtualInputManager, keypress, mouse1click and HapticService press real keys, move the real mouse and rumble the controller.", &mut input) {
            if input {
                s.permissions.insert(PERMIT_INPUT.into());
            } else {
                s.permissions.remove(PERMIT_INPUT);
            }
        }
        let granted: Vec<String> = s.permissions.iter().filter(|p| *p != PERMIT_INPUT).cloned().collect();
        if granted.is_empty() {
            ui.label(RichText::new("Nothing else is allowed yet. Padloom asks the first time a script needs to run as a program or connect to a game.").size(12.0).color(pal().muted));
        }
        for p in granted {
            ui.horizontal(|ui| {
                ui.label(RichText::new(permission_label(&p)).size(12.5));
                if ui.add(ghost_button("Take back")).clicked() {
                    s.permissions.remove(&p);
                }
            });
        }

        ui.add_space(8.0);
        section_title(ui, "Languages");
        ui.horizontal(|ui| {
            if ui.add(ghost_button("Look again")).on_hover_text("Searches this PC for the interpreters again").clicked() {
                exec::redetect();
            }
            if ui.add(ghost_button("Open languages folder")).on_hover_text("A .json manifest put here adds a language the next time Padloom starts").clicked() {
                let dir = exec::manifest_dir("languages");
                std::fs::create_dir_all(&dir).ok();
                crate::platform::open_folder(&dir);
            }
        });
        egui::Grid::new("exec-languages").num_columns(2).striped(true).spacing(vec2(16.0, 4.0)).show(ui, |ui| {
            for lang in exec::languages() {
                ui.label(RichText::new(format!("{}{}", lang.name, if lang.user { " (added)" } else { "" })).size(12.5));
                let (text, color) = match exec::runtime(&lang.id) {
                    Runtime::Builtin => ("Built in".to_string(), pal().teal),
                    Runtime::Found { exe, version, .. } => (format!("{version} · {}", exe.display()), pal().teal),
                    Runtime::Missing => ("Not installed on this PC".to_string(), pal().face_y),
                    Runtime::Checking => ("Looking…".to_string(), pal().muted),
                    Runtime::GameOnly => ("Runs only inside its game".to_string(), pal().muted),
                };
                ui.label(RichText::new(text).size(12.0).color(color));
                ui.end_row();
            }
        });

        ui.add_space(8.0);
        section_title(ui, "Game adapters");
        if ui.add(ghost_button("Open adapters folder")).on_hover_text("A .json manifest put here adds a game the next time Padloom starts").clicked() {
            let dir = exec::manifest_dir("adapters");
            std::fs::create_dir_all(&dir).ok();
            crate::platform::open_folder(&dir);
        }
        egui::Grid::new("exec-adapters").num_columns(3).striped(true).spacing(vec2(16.0, 4.0)).show(ui, |ui| {
            for a in adapters::adapters() {
                ui.label(RichText::new(format!("{}{}", a.name, if a.user { " (added)" } else { "" })).size(12.5));
                let kind = match a.kind.as_str() {
                    "rcon" => "Remote console (RCON)",
                    "roblox-cloud" => "Roblox Open Cloud",
                    _ => "No integration exists",
                };
                ui.label(RichText::new(kind).size(12.0).color(if a.kind == "unavailable" { pal().danger } else { pal().muted }));
                let seen = match (adapters::running(a), adapters::installed(a)) {
                    (true, _) => "running now",
                    (false, Some(_)) => "installed",
                    (false, None) => "not found on this PC",
                };
                ui.label(RichText::new(seen).size(12.0).color(pal().muted));
                ui.end_row();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn as_script(e: &Example) -> ExecScript {
        ExecScript { name: e.name.replace(|c: char| !c.is_ascii_alphanumeric(), ""), language: e.language.into(), target: e.target.into(), kind: e.kind, code: e.code.into(), enabled: true }
    }

    #[test]
    fn library_scripts_name_real_languages_and_targets() {
        for e in EXAMPLES {
            assert!(exec::target(e.language, e.target).is_some(), "{}", e.name);
            if e.language == LUAU {
                assert_eq!(emulation::check(e.code), None, "{}", e.name);
            }
        }
        for kind in ScriptKind::ALL {
            assert_eq!(emulation::check(starter(kind)), None);
        }
        for lang in exec::languages() {
            assert!(EXAMPLES.iter().any(|e| e.language == lang.id), "the library has nothing for {}", lang.name);
            if lang.id == LUAU {
                assert_eq!(emulation::check(&lang.starter), None);
            }
        }
    }

    #[test]
    fn library_scripts_run() {
        // The simulation examples together, in one world.
        let scripts: Vec<emulation::EmuScript> = EXAMPLES.iter().filter(|e| e.target == SIMULATION).map(|e| emulation::EmuScript { name: e.name.replace(' ', ""), kind: e.kind, code: e.code.into(), enabled: true }).collect();
        let log = emulation::run_for_test(&scripts, 3.0);
        let out = log.iter().map(|l| format!("[{:?}] {}", l.level, l.text)).collect::<Vec<_>>().join("\n");
        assert!(!log.iter().any(|l| l.level != Level::Info), "{out}");
        assert!(out.contains("Hello Player1, walk speed is 16") && out.contains("Server got \"hello\" from Player1") && out.contains("Client got back HELLO"), "{out}");
        // The standalone ones for real, each with its own runtime when that is installed here.
        let mut settings = exec::Settings::default();
        for lang in exec::languages() {
            settings.permissions.insert(format!("run:{}", lang.id));
        }
        for e in EXAMPLES.iter().filter(|e| e.target == STANDALONE) {
            if e.language != LUAU && !matches!(exec::runtime_now(e.language), Runtime::Found { .. }) {
                eprintln!("SKIPPED: {} needs {}, which is not installed here", e.name, e.language);
                continue;
            }
            let script = as_script(e);
            let run = exec::execute(&script, &[script.clone()], &settings).unwrap_or_else(|r| panic!("{}: {}", e.name, r.text()));
            let began = std::time::Instant::now();
            while run.running() {
                assert!(began.elapsed() < std::time::Duration::from_secs(60), "{} did not end", e.name);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let out = run.job.log(0).0.iter().map(|l| format!("[{:?}] {}", l.level, l.text)).collect::<Vec<_>>().join("\n");
            assert_eq!(run.job.ended().map(|e| e.1), Some(exec::Outcome::Finished), "{}:\n{out}", e.name);
            assert!(!out.is_empty() && !out.contains("[Error]"), "{}:\n{out}", e.name);
        }
    }

    #[test]
    fn highlighting_covers_every_byte_once() {
        let api = emulation::api();
        let code = "local Players = game:GetService(\"Players\") -- services\nlocal s = `hi {1 + 2}` .. 'x' .. [[long\nstring]]\n--[[ block\ncomment ]] local n = 0x1F + 1.5e3\nprint(typeof(Vector3.new(1, 2, 3)), \"ünï\", n) if not s then return end\n";
        let toks = tokens(code, api);
        let mut at = 0;
        for (_, r) in &toks {
            assert_eq!(r.start, at);
            assert!(code.is_char_boundary(r.end));
            at = r.end;
        }
        assert_eq!(at, code.len());
        let kind = |text: &str| toks.iter().find(|(_, r)| &code[r.clone()] == text).map(|(t, _)| *t);
        assert_eq!(kind("local"), Some(Tok::Keyword));
        assert_eq!(kind("game"), Some(Tok::Known));
        assert_eq!(kind("Vector3"), Some(Tok::Known));
        assert_eq!(kind("\"Players\""), Some(Tok::String));
        assert_eq!(kind("-- services"), Some(Tok::Comment));
        assert_eq!(kind("--[[ block\ncomment ]]"), Some(Tok::Comment));
        assert_eq!(kind("[[long\nstring]]"), Some(Tok::String));
        assert_eq!(kind("0x1F"), Some(Tok::Number));
        // A member name is never coloured as a global, even when a global shares its name.
        assert!(toks.iter().any(|(t, r)| *t == Tok::Plain && code[r.clone()].contains("GetService")));
    }

    #[test]
    fn every_language_is_highlighted_without_losing_a_byte() {
        let samples = [
            ("python", "import os  # ünï\ndef f(x):\n    \"\"\"doc\nstring\"\"\"\n    return f'{x}' + \"a\\\"b\" + 'é\\\\'\nprint(len([1, 2.5]))\n", vec![("import", Tok::Keyword), ("print", Tok::Known), ("# ünï", Tok::Comment), ("\"\"\"doc\nstring\"\"\"", Tok::String), ("2.5", Tok::Number)]),
            ("javascript", "/* block\n*/ const a = `t ${1}\nx`; // line\nconsole.log(a, 'ü', 42);\n", vec![("const", Tok::Keyword), ("console", Tok::Known), ("/* block\n*/", Tok::Comment), ("// line", Tok::Comment), ("`t ${1}\nx`", Tok::String)]),
            ("powershell", "<# note #>\nforeach ($i in 1..3) { write-output \"n $i\" } # end\n", vec![("foreach", Tok::Keyword), ("write-output", Tok::Known), ("<# note #>", Tok::Comment), ("# end", Tok::Comment)]),
            ("lua", "--[[ long ]] local t = { 'a' } -- c\nprint(#t)\n", vec![("local", Tok::Keyword), ("print", Tok::Known), ("--[[ long ]]", Tok::Comment)]),
            ("mcfunction", "# setup\nexecute as @a run say hi\n", vec![("# setup", Tok::Comment)]),
            ("cfg", "// c\nsv_gravity 400\nsay \"hello there\"\n", vec![("// c", Tok::Comment), ("400", Tok::Number), ("\"hello there\"", Tok::String)]),
        ];
        for (id, code, expect) in samples {
            let lang = exec::language(id).unwrap();
            let toks = tokens_generic(code, lang);
            let mut at = 0;
            for (_, r) in &toks {
                assert_eq!(r.start, at, "{id}");
                assert!(code.is_char_boundary(r.end), "{id}");
                at = r.end;
            }
            assert_eq!(at, code.len(), "{id}");
            for (text, tok) in expect {
                assert_eq!(toks.iter().find(|(_, r)| &code[r.clone()] == text).map(|(t, _)| *t), Some(tok), "{id}: {text:?} in {toks:?}");
            }
        }
        // Unfinished strings and comments at the end of the text.
        for (id, code) in [("python", "x = 'abc\\"), ("python", "\"\"\"open"), ("javascript", "/* open"), ("javascript", "`open é"), ("powershell", "<# open")] {
            let toks = tokens_generic(code, exec::language(id).unwrap());
            assert_eq!(toks.last().map(|(_, r)| r.end), Some(code.len()), "{id}: {code}");
        }
    }

    #[test]
    fn autocomplete_suggests_from_what_is_emulated() {
        let api = emulation::api();
        let at = |code: &str| suggest(code, code.len(), api, true).items;
        assert!(at("local p = game:GetService(\"Pla").contains(&"Players".to_string()));
        assert_eq!(at("game:GetService(\"Play"), vec!["Players".to_string()]);
        assert!(at("workspace.Curr").contains(&"CurrentCamera".to_string()));
        assert!(at("local x = Enum.KeyCode.Spa").contains(&"Space".to_string()));
        assert!(at("Enum.").contains(&"KeyCode".to_string()));
        assert!(at("task.").contains(&"wait".to_string()) && at("task.").contains(&"spawn".to_string()));
        assert!(at("Vector3.").contains(&"new".to_string()));
        assert!(at("Instance.new(\"Par").contains(&"Part".to_string()));
        assert!(at("part.Touc").contains(&"Touched".to_string()));
        assert!(at("humanoid:Take").contains(&"TakeDamage".to_string()));
        assert!(at("loc").contains(&"local".to_string()));
        assert!(at("pri").contains(&"print".to_string()));
        assert!(at("local x = 1 -- pri").is_empty());
        assert!(at("print(\"some pri").is_empty());
        assert!(at("local x = ").is_empty());
        let s = suggest("game:GetService(\"Play\")", 21, api, true);
        assert_eq!((s.start, s.end), (17, 21));
    }

    #[test]
    fn standalone_luau_is_not_offered_the_simulated_game() {
        let api = emulation::api();
        let at = |code: &str| suggest(code, code.len(), api, false).items;
        assert!(at("pri").contains(&"print".to_string()) && at("ta").contains(&"task".to_string()) && at("loc").contains(&"local".to_string()));
        assert!(at("task.").contains(&"wait".to_string()) && at("math.fl").contains(&"floor".to_string()));
        // Nothing from Roblox: no game, no services, no Instance classes, no data types.
        assert!(at("ga").iter().all(|s| s != "game") && at("work").is_empty() && at("Vec").is_empty() && at("Inst").is_empty());
        assert!(at("game:GetService(\"Pla").is_empty() && at("Instance.new(\"Par").is_empty() && at("part.Touc").is_empty() && at("Enum.").is_empty());
    }

    #[test]
    fn other_languages_suggest_their_own_words_and_the_scripts_names() {
        let py = exec::language("python").unwrap();
        let at = |code: &str| suggest_generic(code, code.len(), py).items;
        assert!(at("pri").contains(&"print".to_string()) && at("imp").contains(&"import".to_string()));
        assert_eq!(at("total_count = 3\nprint(tot"), vec!["total_count".to_string()]);
        assert!(at("p").is_empty() && at("x = 1  # pri").is_empty() && at("s = 'pri").is_empty() && at("12").is_empty());
        let ps = exec::language("powershell").unwrap();
        let items = suggest_generic("Write-O", 7, ps);
        assert_eq!((items.start, items.end), (0, 7));
        assert!(items.items.contains(&"Write-Output".to_string()), "{:?}", items.items);
    }
}
