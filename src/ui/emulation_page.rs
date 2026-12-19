//! Emulation page: write Script, LocalScript and ModuleScript code in Luau and run it in a small
//! Roblox-like world, with an output log, a command bar, an explorer and a live preview.

use super::theme::*;
use super::App;
use crate::emulation::{self, Api, Draw, EmuScript, Level, ScriptKind, State};
use crate::model::Config;
use crate::storage;
use eframe::egui::{self, text::LayoutJob, Color32, FontId, RichText, Rounding, Stroke, TextFormat, vec2};
use std::sync::atomic::Ordering;

const INTRO: &str = "Runs Roblox-style Luau in a world of its own: game:GetService(...), Players.LocalPlayer, Instances, events, remotes, tasks and the data types. \
Scripts run on the server side, LocalScripts on the client side, and ModuleScripts when something requires them. Nothing here touches a real Roblox game.";

struct Example {
    name: &'static str,
    about: &'static str,
    kind: ScriptKind,
    code: &'static str,
}

const EXAMPLES: &[Example] = &[
    Example {
        name: "Services and LocalPlayer",
        about: "game:GetService, Players.LocalPlayer and keyboard input",
        kind: ScriptKind::LocalScript,
        code: "local Players = game:GetService(\"Players\")\nlocal UserInputService = game:GetService(\"UserInputService\")\nlocal RunService = game:GetService(\"RunService\")\n\nlocal player = Players.LocalPlayer\nlocal character = player.Character or player.CharacterAdded:Wait()\nlocal humanoid = character:WaitForChild(\"Humanoid\")\nprint(`Hello {player.Name}, walk speed is {humanoid.WalkSpeed}`)\n\nUserInputService.InputBegan:Connect(function(input, processed)\n    if processed then return end\n    if input.KeyCode == Enum.KeyCode.E then\n        print(\"E pressed at\", character:GetPivot().Position)\n    end\nend)\n\nhumanoid.Jumping:Connect(function(active)\n    if active then print(\"Jump!\") end\nend)\n\nlocal elapsed = 0\nRunService.Heartbeat:Connect(function(dt)\n    elapsed += dt\n    if elapsed >= 5 then\n        elapsed = 0\n        print(\"Still running, health\", humanoid.Health)\n    end\nend)\n",
    },
    Example {
        name: "Touch pad",
        about: "A part that changes colour and heals whoever steps on it",
        kind: ScriptKind::Script,
        code: "local Players = game:GetService(\"Players\")\nlocal TweenService = game:GetService(\"TweenService\")\n\nlocal pad = Instance.new(\"Part\")\npad.Name = \"Pad\"\npad.Anchored = true\npad.Size = Vector3.new(8, 1, 8)\npad.Position = Vector3.new(0, 0.5, -16)\npad.Color = Color3.fromRGB(0, 170, 255)\npad.Parent = workspace\n\nlocal busy = false\npad.Touched:Connect(function(hit)\n    local player = Players:GetPlayerFromCharacter(hit.Parent)\n    if not player or busy then return end\n    busy = true\n    print(player.Name, \"stepped on the pad\")\n    local humanoid = hit.Parent:FindFirstChildOfClass(\"Humanoid\")\n    if humanoid then humanoid.Health = humanoid.MaxHealth end\n    local flash = TweenService:Create(pad, TweenInfo.new(0.4, Enum.EasingStyle.Sine, Enum.EasingDirection.Out, 0, true), { Color = Color3.fromRGB(255, 200, 0) })\n    flash:Play()\n    flash.Completed:Wait()\n    busy = false\nend)\n",
    },
    Example {
        name: "Remote event (server)",
        about: "Pairs with \"Remote event (client)\": answers a request from the client",
        kind: ScriptKind::Script,
        code: "local ReplicatedStorage = game:GetService(\"ReplicatedStorage\")\n\nlocal remote = Instance.new(\"RemoteEvent\")\nremote.Name = \"Greet\"\nremote.Parent = ReplicatedStorage\n\nremote.OnServerEvent:Connect(function(player, message: string)\n    print(`Server got \"{message}\" from {player.Name}`)\n    remote:FireClient(player, string.upper(message))\nend)\n",
    },
    Example {
        name: "Remote event (client)",
        about: "Pairs with \"Remote event (server)\": press G to send a message",
        kind: ScriptKind::LocalScript,
        code: "local ReplicatedStorage = game:GetService(\"ReplicatedStorage\")\nlocal UserInputService = game:GetService(\"UserInputService\")\n\nlocal remote = ReplicatedStorage:WaitForChild(\"Greet\")\nremote.OnClientEvent:Connect(function(reply)\n    print(\"Client got back\", reply)\nend)\n\nremote:FireServer(\"hello\")\nUserInputService.InputBegan:Connect(function(input)\n    if input.KeyCode == Enum.KeyCode.G then\n        remote:FireServer(\"g pressed\")\n    end\nend)\n",
    },
];

fn unique(list: &[EmuScript], base: &str) -> String {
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

fn highlight(code: &str, api: &Api) -> LayoutJob {
    let p = pal();
    let font = FontId::monospace(13.0);
    let mut job = LayoutJob::default();
    for (tok, range) in tokens(code, api) {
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
fn suggest(code: &str, cursor: usize, api: &Api) -> Suggest {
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

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Panel {
    #[default]
    Output,
    Explorer,
    Preview,
    Reference,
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
    /// The scripts as they were when the session started.
    started: Option<Vec<EmuScript>>,
    reference_filter: String,
}

fn level_color(level: Level) -> Color32 {
    match level {
        Level::Info => pal().text,
        Level::Warn => pal().face_y,
        Level::Error => pal().danger,
    }
}

impl App {
    pub(super) fn emulation_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let list_id = egui::Id::new("emu-list");
        let sel_id = egui::Id::new("emu-sel");
        let state_id = egui::Id::new("emu-state");
        let mut list: Vec<EmuScript> = ctx.data_mut(|d| d.get_temp(list_id)).unwrap_or_else(storage::load_emulation);
        let mut sel: usize = ctx.data(|d| d.get_temp(sel_id)).unwrap_or(0);
        let mut st: PageState = ctx.data_mut(|d| d.get_temp(state_id)).unwrap_or_default();
        // Dev aid (--snapshot ... emulation): show the examples running instead of the user's scripts.
        // PADLOOM_SNAPSHOT_EMULATION picks the lower panel: output, explorer, preview or reference.
        let snapshot = self.snapshot.is_some();
        if snapshot && st.started.is_none() {
            list = EXAMPLES.iter().map(|e| EmuScript { name: e.name.replace(|c: char| !c.is_ascii_alphanumeric(), ""), kind: e.kind, code: e.code.into(), enabled: true }).collect();
            st.panel = match std::env::var("PADLOOM_SNAPSHOT_EMULATION").as_deref() {
                Ok("explorer") => Panel::Explorer,
                Ok("preview") => Panel::Preview,
                Ok("reference") => Panel::Reference,
                _ => Panel::Output,
            };
            st.inspect = 2;
            emulation::start(&list);
            emulation::watch();
            emulation::inspect(2);
            st.started = Some(list.clone());
            std::thread::sleep(std::time::Duration::from_millis(900));
        }
        let before = list.clone();
        let api = emulation::api();
        let hwnd = self.hwnd.load(Ordering::Relaxed);
        let run_state = emulation::state();
        let mut preview_shown = false;

        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Emulation", cfg);
            egui::ScrollArea::vertical().id_salt("emu-page").auto_shrink([false, false]).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    match run_state {
                        State::Idle => {
                            if ui.add(primary_button("▶ Run")).on_hover_text("Starts the world and every script that is switched on").clicked() {
                                emulation::start(&list);
                                st.started = Some(list.clone());
                            }
                        }
                        State::Running | State::Paused => {
                            if run_state == State::Running {
                                if ui.add(primary_button("Pause")).on_hover_text("Freezes every script and the world's clock").clicked() {
                                    emulation::set_paused(true);
                                }
                            } else if ui.add(primary_button("Resume")).clicked() {
                                emulation::set_paused(false);
                            }
                            if ui.add(ghost_button("Stop")).clicked() {
                                emulation::stop();
                            }
                            if ui.add(ghost_button("Restart")).on_hover_text("Stops, then runs the scripts as they are now").clicked() {
                                emulation::start(&list);
                                st.started = Some(list.clone());
                            }
                        }
                    }
                    let (label, color) = match run_state {
                        State::Idle => ("Stopped", pal().faint),
                        State::Running => ("Running", pal().teal),
                        State::Paused => ("Paused", pal().face_y),
                    };
                    ui.label(RichText::new(label).color(color).family(semibold()));
                    if run_state != State::Idle && st.started.as_ref().is_some_and(|s| *s != list) {
                        ui.label(RichText::new("Edited since it started: Restart to run the changes.").size(12.0).color(pal().muted));
                    }
                    ui.separator();
                    ui.menu_button("+ New", |ui| {
                        for kind in ScriptKind::ALL {
                            if ui.button(kind.label()).on_hover_text(format!("Lives in {}", kind.home())).clicked() {
                                list.push(EmuScript { name: unique(&list, kind.label()), kind, code: starter(kind).into(), enabled: true });
                                sel = list.len() - 1;
                                ui.close_menu();
                            }
                        }
                    });
                    if ui.add(ghost_button("Import file…")).on_hover_text(".lua, .luau or .txt").clicked() {
                        if let Some(path) = crate::platform::open_script_dialog(hwnd) {
                            match std::fs::read(&path) {
                                Ok(bytes) => {
                                    let code = String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').replace("\r\n", "\n");
                                    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Imported".into());
                                    let lower = path.to_string_lossy().to_ascii_lowercase();
                                    let kind = if lower.contains(".client.") || code.contains("LocalPlayer") {
                                        ScriptKind::LocalScript
                                    } else if lower.contains(".server.") {
                                        ScriptKind::Script
                                    } else if code.trim_end().lines().last().is_some_and(|l| l.trim_start().starts_with("return ")) {
                                        ScriptKind::ModuleScript
                                    } else {
                                        ScriptKind::Script
                                    };
                                    list.push(EmuScript { name: unique(&list, &stem), kind, code, enabled: true });
                                    sel = list.len() - 1;
                                }
                                Err(e) => self.notify(format!("Could not read the file: {e}"), true),
                            }
                        }
                    }
                    if ui.add(ghost_button("Paste as new")).on_hover_text("Makes a script from what you've copied").clicked() {
                        if let Some(text) = crate::platform::clipboard_text() {
                            let code = text.replace("\r\n", "\n");
                            if !code.trim().is_empty() {
                                let kind = if code.contains("LocalPlayer") { ScriptKind::LocalScript } else { ScriptKind::Script };
                                list.push(EmuScript { name: unique(&list, kind.label()), kind, code, enabled: true });
                                sel = list.len() - 1;
                            }
                        }
                    }
                    ui.menu_button("Examples", |ui| {
                        ui.set_min_width(300.0);
                        for e in EXAMPLES {
                            if ui.add(egui::Button::new(RichText::new(e.name).family(semibold())).fill(Color32::TRANSPARENT)).on_hover_text(e.about).clicked() {
                                list.push(EmuScript { name: unique(&list, &e.name.replace(|c: char| !c.is_ascii_alphanumeric(), "")), kind: e.kind, code: e.code.into(), enabled: true });
                                sel = list.len() - 1;
                                ui.close_menu();
                            }
                        }
                    });
                });
                ui.add_space(4.0);
                ui.label(RichText::new(INTRO).size(12.0).color(pal().muted));
                ui.add_space(10.0);

                if list.is_empty() {
                    ui.label(RichText::new("No scripts yet. Make one with + New, import a file, or start from an example. You can still press Run and use the command bar.").color(pal().faint));
                } else {
                    sel = sel.min(list.len() - 1);
                    ui.horizontal_wrapped(|ui| {
                        for (i, s) in list.iter().enumerate() {
                            let on = i == sel;
                            let tag = match s.kind {
                                ScriptKind::Script => "S",
                                ScriptKind::LocalScript => "L",
                                ScriptKind::ModuleScript => "M",
                            };
                            let color = if !s.enabled { pal().faint } else if on { pal().text } else { pal().muted };
                            let b = egui::Button::new(RichText::new(format!("{tag}  {}", s.name)).color(color))
                                .min_size(vec2(0.0, 28.0))
                                .fill(if on { pal().accent_dim } else { Color32::TRANSPARENT })
                                .stroke(Stroke::new(1.0_f32, if on { pal().accent } else { pal().border }))
                                .rounding(Rounding::same(7.0));
                            if ui.add(b).on_hover_text(format!("{} in {}{}", s.kind.label(), s.kind.home(), if s.enabled { "" } else { " (switched off)" })).clicked() {
                                sel = i;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    let mut delete = false;
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label("Name");
                            let old = list[sel].name.clone();
                            let r = ui.add(egui::TextEdit::singleline(&mut list[sel].name).desired_width(200.0));
                            if r.lost_focus() && (list[sel].name.trim().is_empty() || list.iter().filter(|s| s.name == list[sel].name).count() > 1) {
                                list[sel].name = old;
                            }
                            let mut kind = list[sel].kind;
                            if segmented(ui, &mut kind, &[(ScriptKind::Script, "Script"), (ScriptKind::LocalScript, "LocalScript"), (ScriptKind::ModuleScript, "ModuleScript")]) {
                                list[sel].kind = kind;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add(ghost_button("Delete")).clicked() {
                                    delete = true;
                                }
                                toggle(ui, &mut list[sel].enabled).on_hover_text("Switched-off scripts are left out when you press Run");
                                ui.label(RichText::new("On").color(pal().muted));
                            });
                        });
                        ui.label(RichText::new(format!("Lives in {}.{}", list[sel].kind.home(), list[sel].name)).size(12.0).color(pal().faint));
                        ui.add_space(6.0);
                        self.emulation_editor(ui, &mut list[sel].code, &mut st, api);
                    });
                    if delete {
                        list.remove(sel);
                        sel = sel.saturating_sub(1);
                        st.suggest = Suggest::default();
                    }
                }

                ui.add_space(10.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    segmented(ui, &mut st.panel, &[(Panel::Output, "Output"), (Panel::Explorer, "Explorer"), (Panel::Preview, "Preview"), (Panel::Reference, "Reference")]);
                    ui.add_space(8.0);
                    match st.panel {
                        Panel::Output => emulation_output(ui, &mut st, run_state),
                        Panel::Explorer => emulation_explorer(ui, &mut st, run_state),
                        Panel::Preview => {
                            preview_shown = true;
                            emulation_preview(ui, &mut st, run_state, hwnd);
                        }
                        Panel::Reference => emulation_reference(ui, &mut st, api),
                    }
                });
            });
        });

        if !preview_shown {
            st.preview_focus = false;
            emulation::clear_preview(hwnd);
        }
        if run_state != State::Idle {
            ctx.request_repaint_after(std::time::Duration::from_millis(if preview_shown { 33 } else { 150 }));
        }
        if list != before && !snapshot {
            if let Err(e) = storage::save_emulation(&list) {
                self.notify(format!("Could not save the emulation scripts: {e}"), true);
            }
        }
        ctx.data_mut(|d| {
            d.insert_temp(list_id, list);
            d.insert_temp(sel_id, sel);
            d.insert_temp(state_id, st);
        });
    }

    /// The code editor: Luau colours, a syntax-error line, and suggestions (Tab takes one).
    fn emulation_editor(&mut self, ui: &mut egui::Ui, code: &mut String, st: &mut PageState, api: &'static Api) {
        let id = ui.make_persistent_id("emu-editor");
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
            let mut job = highlight(text, api);
            job.wrap.max_width = wrap;
            ui.fonts(|f| f.layout_job(job))
        };
        let output = egui::ScrollArea::vertical()
            .id_salt("emu-code")
            .max_height(420.0)
            .show(ui, |ui| egui::TextEdit::multiline(code).id(id).code_editor().desired_rows(20).desired_width(f32::INFINITY).hint_text("Write or paste Luau here").layouter(&mut layouter).show(ui))
            .inner;

        // Suggestions for the word at the cursor.
        let mut clicked: Option<String> = None;
        if output.response.has_focus() {
            if let Some(range) = output.cursor_range.filter(|r| r.primary.ccursor == r.secondary.ccursor) {
                let chars = range.primary.ccursor.index;
                let byte = code.char_indices().nth(chars).map_or(code.len(), |(i, _)| i);
                let mut next = suggest(code, byte, api);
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

        match emulation::check(code) {
            Some((line, message)) => {
                ui.label(RichText::new(format!("Line {line}: {message}")).size(12.5).color(pal().danger));
            }
            None => {
                ui.label(RichText::new(format!("No syntax errors · {} lines", code.lines().count().max(1))).size(12.0).color(pal().faint));
            }
        }
    }
}

fn emulation_output(ui: &mut egui::Ui, st: &mut PageState, run_state: State) {
    let (lines, _) = emulation::log(0);
    ui.horizontal(|ui| {
        segmented(ui, &mut st.filter, &[(Filter::All, "All"), (Filter::Warnings, "Warnings"), (Filter::Errors, "Errors")]);
        let errors = lines.iter().filter(|l| l.level == Level::Error).count();
        let warnings = lines.iter().filter(|l| l.level == Level::Warn).count();
        ui.label(RichText::new(format!("{} lines · {warnings} warnings · {errors} errors", lines.len())).size(12.0).color(pal().muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(ghost_button("Clear")).clicked() {
                emulation::clear_log();
            }
            if ui.add(ghost_button("Copy")).clicked() {
                let text = lines.iter().map(|l| format!("{:8.2}  {}", l.time, l.text)).collect::<Vec<_>>().join("\n");
                ui.ctx().copy_text(text);
            }
        });
    });
    ui.add_space(6.0);
    // One row per text line, so error traces keep their shape.
    let rows: Vec<(f32, Level, &str, bool)> = lines
        .iter()
        .filter(|l| match st.filter {
            Filter::All => true,
            Filter::Warnings => l.level != Level::Info,
            Filter::Errors => l.level == Level::Error,
        })
        .flat_map(|l| l.text.split('\n').enumerate().map(move |(i, t)| (l.time, l.level, t, i == 0)))
        .collect();
    let row_h = ui.text_style_height(&egui::TextStyle::Monospace).max(15.0);
    egui::Frame::none().fill(pal().inset).rounding(Rounding::same(7.0)).inner_margin(egui::Margin::same(8.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt("emu-log").max_height(220.0).min_scrolled_height(220.0).auto_shrink([false, false]).stick_to_bottom(true).show_rows(ui, row_h, rows.len(), |ui, range| {
            for (time, level, text, first) in &rows[range] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let stamp = if *first { format!("{time:7.2}") } else { " ".repeat(7) };
                    ui.label(RichText::new(stamp).monospace().size(12.0).color(pal().faint));
                    ui.add(egui::Label::new(RichText::new(*text).monospace().size(12.0).color(level_color(*level))).wrap_mode(egui::TextWrapMode::Extend));
                });
            }
        });
        if rows.is_empty() {
            ui.label(RichText::new(if run_state == State::Idle { "Press Run: print, warn and errors show up here." } else { "Nothing printed yet." }).size(12.0).color(pal().faint));
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(">").monospace().color(pal().accent));
        let hint = if run_state == State::Idle { "Command bar: press Run first" } else { "Run a line of Luau in the running world, e.g. workspace.Gravity = 50" };
        let r = ui.add_enabled(run_state != State::Idle, egui::TextEdit::singleline(&mut st.command).font(egui::TextStyle::Monospace).desired_width(ui.available_width() - 70.0).hint_text(hint));
        if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            if let Some(last) = st.history.last() {
                st.command = last.clone();
            }
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.add_enabled(run_state != State::Idle, ghost_button("Run")).clicked() || enter) && !st.command.trim().is_empty() {
            emulation::command(st.command.clone());
            st.history.push(std::mem::take(&mut st.command));
            r.request_focus();
        }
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

fn emulation_reference(ui: &mut egui::Ui, st: &mut PageState, api: &Api) {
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
    ui.label(RichText::new("The full write-up is in docs/emulation.md.").size(12.0).color(pal().faint));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_have_no_syntax_errors() {
        for e in EXAMPLES {
            assert_eq!(emulation::check(e.code), None, "{}", e.name);
        }
        for kind in ScriptKind::ALL {
            assert_eq!(emulation::check(starter(kind)), None);
        }
    }

    #[test]
    fn examples_run_without_errors() {
        let scripts: Vec<EmuScript> = EXAMPLES.iter().map(|e| EmuScript { name: e.name.replace(' ', ""), kind: e.kind, code: e.code.into(), enabled: true }).collect();
        let log = emulation::run_for_test(&scripts, 3.0);
        let out = log.iter().map(|l| format!("[{:?}] {}", l.level, l.text)).collect::<Vec<_>>().join("\n");
        assert!(!log.iter().any(|l| l.level != Level::Info), "{out}");
        assert!(out.contains("Hello Player1, walk speed is 16") && out.contains("Server got \"hello\" from Player1") && out.contains("Client got back HELLO"), "{out}");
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
    fn autocomplete_suggests_from_what_is_emulated() {
        let api = emulation::api();
        let at = |code: &str| suggest(code, code.len(), api).items;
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
        let s = suggest("game:GetService(\"Play\")", 21, api);
        assert_eq!((s.start, s.end), (17, 21));
    }
}
