# Execution

The Execution tab writes and runs scripts. It replaces the Emulation tab of v1.25: everything that
tab did is still here as the **Roblox simulation** target, and your scripts were carried over.

Padloom is not an injector or an "executor". It never attaches to, reads or writes another program's
memory, and it does not work around any game's anti-cheat. A script reaches a game only through an
interface that game's makers publish for the purpose.

## The three layers

| Layer | What it is | Where it lives |
|---|---|---|
| Editor | The page: script list, editor, highlighting, autocomplete, console, run manager, history, settings | `src/ui/execution_page.rs` |
| Runtime engine | Starts, stops and tracks runs, enforces limits and permissions, keeps history | `src/execution.rs`, `src/execution/process.rs` |
| Game integration | One adapter per game, each speaking that game's own scripting interface | `src/execution/adapters.rs`, `src/execution/rcon.rs` |

Languages and adapters are described by manifests, not by code in the engine, so the engine is not
built around any one game and either kind can be added without rebuilding Padloom (see
[Adding a language or a game](#adding-a-language-or-a-game)).

## Where a script runs

Every script has a language and a target. Each target carries one of these labels everywhere it is
shown, so a simulated run can never be mistaken for a real one:

| Label | Meaning |
|---|---|
| **Sandboxed** | Luau inside Padloom. No files, network, other programs or game. |
| **Local program** | A real interpreter on this PC runs the script as a normal program. Not sandboxed: it has your Windows account's access. |
| **Simulated** | Padloom's stand-in Roblox world. Game data it returns is the simulation's own, not from any real game. |
| **Live game** | Sent to a real game or server through its scripting interface. What comes back is what the game answered. |
| **Not available** | No genuine integration exists. Execute shows why and runs nothing. |

Padloom never falls back from one to another. If a live game cannot be reached the run fails with
the reason; it is not quietly run in the simulation instead.

## Languages

| Language | Standalone runtime | Also runs on |
|---|---|---|
| Luau | Built into Padloom (Sandboxed) | Roblox simulation, Roblox Open Cloud |
| Python | `python`, `py -3` or `python3` on this PC | |
| JavaScript | `node` on this PC | |
| PowerShell | `pwsh`, else Windows PowerShell | |
| Lua | `lua`, `lua54`, `lua5.4`, `lua53` or `luajit` on this PC | Factorio |
| Minecraft commands | none: a game-only language | Minecraft server |
| Source console commands | none: a game-only language | Source dedicated server |

Padloom ships only Luau. The others need their interpreter installed; Settings on the page lists
what was found and where, and **Look again** searches again after you install one. A language whose
interpreter is missing gives a clear error on Execute. An interpreter counts as found only if it
answers its version command, so the Microsoft Store placeholder for Python is not mistaken for
Python.

## Game adapters

| Adapter | Interface | Setup |
|---|---|---|
| Minecraft server (RCON) | Minecraft Java's remote console | In `server.properties`: `enable-rcon=true`, `rcon.password`, `rcon.port=25575` |
| Factorio (RCON) | Factorio's remote console; the script runs as Lua in the game via `/silent-command` | Start with `--rcon-port 27015 --rcon-password <password>` |
| Source dedicated server (RCON) | Source RCON | `rcon_password` in `server.cfg`; the game port, 27015 by default |
| Roblox Open Cloud | Roblox's Luau Execution API: the script runs on a Roblox server in a place you own | An API key with the `luau-execution-sessions` write permission, the universe ID and the place ID |
| Roblox game client | none | Always "Not available": Roblox offers no interface for running your own scripts in the client and forbids injecting them |

The page shows, for the selected adapter, whether the game is installed or running on this PC, and
whether the connection works (RCON adapters are checked by logging in; Open Cloud is only marked
"ready" once its settings are filled in, because the API has no call that tests a key without
running something). Passwords and API keys are encrypted with Windows DPAPI for your account before
they are saved, and are sent only to the server you entered.

What a script can use in a live game is that game's own API: Minecraft's commands, Factorio's
`game`, `script`, `storage` and `rcon.print`, a Source server's console commands and variables, and
the real DataModel of your Roblox place. Padloom adds nothing to them and removes nothing.

## Running scripts

- **Execute** runs the selected script on its target. **Stop** ends it, **Restart** stops it and
  runs it as it is now. Luau runs can also be paused.
- Any number of scripts can run at once; the **Running** panel lists them with stop, pause, restart
  and a link to each one's console. The Roblox simulation is one shared world: Execute on any
  simulation script starts the world with every simulation script that is switched on.
- A script may finish at once, wait on timers or promises, react to events, or run until stopped.
  A standalone run ends when the script and everything it started has finished.
- The **Console** shows output with timestamps, warnings and errors, with filters, copy and clear.
  For Luau there is a command bar that runs a line inside the running script.
- Errors from the last run are shown under the editor with their line number (**diagnostics**);
  Luau is also syntax-checked as you type.
- **History** keeps the last 200 runs with their target, duration and result
  (`%APPDATA%\Padloom\execution-history.json`).
- Scripts never run on Padloom's interface thread, so a stuck script cannot freeze the app.

## Limits and permissions

| Setting | Default | Applies to |
|---|---|---|
| Memory per script | 512 MB | A Luau script's memory; or a program and everything it starts (a Windows job object) |
| Luau watchdog | 10 s | A Luau task that runs this long without yielding is ended |
| Program time limit | none | A standalone program is ended after this long |

Padloom asks the first time a script needs something sensitive, and remembers the answer until you
take it back under Settings:

- running a language as a program on this PC (one permission per language),
- connecting to a game (one per adapter),
- letting simulated Roblox scripts send real input and rumble (off by default; in v1.25 it was
  always on).

## The Roblox simulation

Runs Roblox-style Luau in a small world of its own: a data model with services, Instances, a player
with a character, a simple physics step, and your keyboard, mouse and controller as input. It does
not connect to Roblox. The **Reference** panel lists every service, class, data type, enum, global
and member that exists, built from the running code. Anything not on it raises an error
(`X is not a valid member of Y`); nothing is a silent stub. The **Explorer** and **Preview** panels
show the live Instance tree and a drawing of the world you can click into and play.

Each script is a **Script** (ServerScriptService), a **LocalScript** (StarterPlayerScripts) or a
**ModuleScript** (ReplicatedStorage).

### What is emulated

- **Script types:** Script, LocalScript, ModuleScript, with `script`, `script.Parent`, `script.Name`, and `require` (cached, one return value, cyclic requires reported).
- **Services:** Players, Workspace, ReplicatedStorage, ServerStorage, ServerScriptService, RunService, UserInputService, TweenService, Lighting, SoundService, HttpService, DataStoreService, MemoryStoreService, TeleportService, MarketplaceService, CollectionService, PathfindingService, PhysicsService, ContextActionService, ProximityPromptService, StarterGui, TextChatService, Teams, Debris, GuiService, StarterPlayer, ReplicatedFirst, ContentProvider, LocalizationService, TextService, HapticService.
- **Instances:** the tree methods (`FindFirstChild`, `WaitForChild`, `GetDescendants`, `IsA`, `Clone`, `Destroy`, ...), attributes, tags, `Changed`, `GetPropertyChangedSignal`, `ChildAdded`, `AncestryChanged`, `Destroying` and the rest; parts, models, humanoids, cameras, tools, seats, welds, values, sounds, animations, proximity prompts and the common GUI classes.
- **Player and character:** `Players.LocalPlayer`, `PlayerAdded`, `CharacterAdded`, a character with Humanoid and HumanoidRootPart, health, damage, death and respawn, walking, jumping, humanoid states, `MoveTo`.
- **Events and remotes:** `Connect`, `Once`, `Wait`, `Disconnect`; RemoteEvent, UnreliableRemoteEvent, RemoteFunction, BindableEvent, BindableFunction. Each method is checked for the side it may be called from (`FireServer` only from a LocalScript, and so on).
- **Scheduling:** `task.wait`, `spawn`, `defer`, `delay`, `cancel`, plus `wait`, `spawn`, `delay`, `tick`, `time`, and the RunService events in their frame order at 60 frames per second.
- **Data types:** Vector2, Vector3, Vector2int16, Vector3int16, CFrame, Color3, BrickColor, UDim, UDim2, Rect, Region3, Ray, RaycastParams, RaycastResult, OverlapParams, TweenInfo, NumberRange, NumberSequence, NumberSequenceKeypoint, ColorSequence, ColorSequenceKeypoint, PhysicalProperties, Random, DateTime, Font, Axes, Faces, Enum.
- **Language and libraries:** real Luau, so type annotations, type aliases, generics, unions and intersections, compound assignment, string interpolation, `continue`, and `math`, `string`, `table`, `coroutine`, `utf8`, `os`, `bit32`, `buffer`, `debug` (`traceback` and `info`).

### What is different from Roblox

Padloom is a compatibility layer, not the Roblox engine. These are the places where it is simpler.

| Area | In Padloom |
|---|---|
| Client and server | One local play session: the server side and one client, Player1, share one world. There is no replication boundary or network delay, and a ModuleScript is loaded once for both sides. Remote arguments are still copied the way Roblox copies them |
| Physics | Boxes only. Gravity, landing, resting, touch events, raycasts and overlap queries all use each part's bounding box. No joints other than WeldConstraint, no friction or slopes, and a character does not push loose parts |
| Rendering | The preview draws parts as flat-shaded boxes and GUI objects as rectangles and text. No lighting, meshes, textures or images |
| Sound and animation | Sounds and animation tracks keep their playing state and fire their events, but there is no audio, `TimeLength` is 0, and a track is one second long with no keyframes |
| Network and assets | `HttpService:GetAsync`, `PostAsync` and `RequestAsync` raise an error, as does `require` with an asset id. JSON, GUIDs and URL encoding work. `ContentProvider:PreloadAsync` returns at once |
| TeleportService, MarketplaceService | Behave as they do in a Studio test: teleports fail with `TeleportInitFailed`, purchase prompts close without a purchase, ownership checks return false |
| DataStoreService | Works, including `UpdateAsync`, ordered stores and pages, and saves to `%APPDATA%\Padloom\emulation-datastores.json`. No request limits |
| MemoryStoreService | Sorted maps, hash maps and queues work for the length of a session and honour expiry |
| `task.synchronize`, `task.desynchronize` | Return at once. Scripts always run serially |
| Random | Repeatable for a given seed, but not the same sequence as Roblox |
| BrickColor | The common named colours, not the whole palette |
| Text | Measured with an average glyph width, so `TextBounds` and `TextService:GetTextSize` are approximate. TextBox typing assumes a US keyboard layout |
| Input | The mouse wheel is not reported. Touch, gyro and VR input do not exist |
| `AnimationService` | Not a Roblox service, so `game:GetService("AnimationService")` raises the same error Roblox does. Use `Humanoid:LoadAnimation` or an `Animator` |
| `loadstring`, plugins, CoreGui | Not available |

### Input and Padloom's extras

With a game or another window in front, scripts read your keys, mouse and controller there, under the
same "Only in games" rule as the Scripts tab. With Padloom in front, they only read input after you
click the preview, so typing in the editor never moves the character.

These are Padloom additions, not Roblox APIs. They send real input, under the same rule, and only
when **Let simulated Roblox scripts send real input** is switched on under Settings (it is off by
default; with it off they do nothing):
`VirtualInputManager`, `VirtualUser`, and the globals `mouse1click`, `mouse1press`, `mouse1release`,
`mouse2click`, `mouse2press`, `mouse2release`, `mousemoverel`, `mousemoveabs`, `mousescroll`,
`keypress`, `keyrelease`. `HapticService` drives the real controller's rumble motors under the same permission.

## Adding a language or a game

Put a `.json` file in `%APPDATA%\Padloom\execution\languages` or
`%APPDATA%\Padloom\execution\adapters` (Settings has buttons that open them) and restart Padloom.
A manifest with the id of a built-in one replaces it (Luau itself cannot be replaced). The built-in manifests,
`src/execution/languages.json` and `src/execution/adapters.json`, are the full examples.

A language:

```json
{
  "id": "ruby", "name": "Ruby", "extensions": ["rb"],
  "commands": [{ "run": ["ruby", "{file}"], "version": ["--version"] }],
  "line_comments": ["#"], "quotes": "\"'",
  "keywords": ["def", "end", "if", "else"], "builtins": ["puts", "print"],
  "starter": "puts 'Hello from Ruby'\n", "about": "Uses the Ruby installed on this PC."
}
```

`commands` are tried in order; `{file}` is the script. Leave `commands` out for a language that only
runs inside a game. The rest drives highlighting and autocomplete.

An adapter for a game with an RCON console:

```json
{
  "id": "mygame-rcon", "game": "My Game", "name": "My Game server (RCON)", "kind": "rcon",
  "languages": ["cfg"], "default_port": 27015, "marker": true, "comment": "//",
  "processes": ["mygame_server.exe"], "detect": ["%ProgramFiles%\\My Game"],
  "setup": "Set rcon_password in server.cfg."
}
```

`kind` is `rcon`, `roblox-cloud` or `unavailable` (with a `reason`). `whole` sends the script as one
command instead of line by line, `prefix` is put before each command, `strip_slash` drops a leading
`/`, and `marker` should be off for servers that do not answer an empty follow-up packet. A game
whose interface is something other than RCON needs a new adapter kind in
`src/execution/adapters.rs`.

## Saved data and migration

Scripts and settings are in `%APPDATA%\Padloom\execution.json`. The first time this version starts
without that file it reads v1.25's `emulation.json`, turns each script into a Luau script on the
Roblox simulation target with its name, type, code and on/off state unchanged, and leaves the old
file where it was. Simulated DataStores stay in `emulation-datastores.json`.

## Limitations

- **Local programs are not sandboxed.** Python, JavaScript, PowerShell and Lua scripts can do
  whatever your account can. The memory cap, time limit and Stop cover the program and everything
  it starts, but the program is placed under that control just after it starts, so something it
  launches in its very first instant could escape it.
- **Programs have no keyboard input.** A script that reads typed input sees the end of input.
- **Only Luau is checked while you type.** Other languages are checked by their interpreter or game
  when they run.
- **Autocomplete outside Luau is word-based**: the language's keywords and common names, and names
  already in the script. It does not know types or a game's API.
- **RCON:** a command is at most 4000 bytes. A stopped run does not undo commands already sent.
  Factorio replies are read as a single packet, so a very long reply can be cut short. The password
  crosses the network unencrypted, as the protocol defines; use it on a network you trust.
- **Roblox Open Cloud:** a task cannot be cancelled once sent (Stop only stops waiting), runs for
  at most 5 minutes, and has no player. Output appears when Roblox reports it, not line by line.
- **Not tested against the real services.** The RCON and Open Cloud adapters are tested against
  local stand-in servers that speak the same protocols. They have not been run against a real
  Minecraft, Factorio or Source server, or against Roblox. The Open Cloud request and response
  field names follow Roblox's published API as understood when written.
- **Game detection is a hint.** It looks in the usual install folders and at running process
  names, and can miss an install elsewhere.
- **No Lua interpreter is bundled**, and `loadstring` is not available in Luau.
- **Luau engine.** Padloom's script engine is Luau (through `mlua`), compiled into the app. The
  Scripts tab uses it too; compared with Lua 5.4 there is no `goto` or integer subtype, and bitwise
  work goes through `bit32`.

## Tests

`cargo test` covers every runtime and adapter: `src/execution/tests.rs` (manifests, migration,
permissions, limits, stopping, concurrency, history, diagnostics, real Python, Node and PowerShell
runs when they are installed, and each adapter against a stand-in server),
`src/emulation/tests.rs` with `src/emulation/tests/*.luau` (the simulation, feature by feature) and
the tests in `src/ui/execution_page.rs` (library scripts, highlighting, autocomplete). A runtime
that is not installed is reported as SKIPPED in the test output. Not covered: real games and
Roblox's service, real controller input and rumble, and sending real input from the simulation.
