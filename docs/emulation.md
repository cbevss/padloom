# Emulation

The Emulation tab runs Roblox-style Luau inside Padloom. It is a small world of its own: a data model
with services, Instances, a player with a character, a simple physics step, and your real keyboard,
mouse and controller as input. It does not connect to Roblox, attach to a running game, or load
anything from the internet.

The **Reference** panel on the page lists every service, class, data type, enum, global and member
that exists. That list is built from the running code, so it is always exact. Anything not on it
raises an error when a script uses it (`X is not a valid member of Y`), as a misspelt name would in
Roblox. Nothing is a silent stub.

## Using the page

| Part | What it does |
|---|---|
| Script list | Each script is a **Script** (server side, in ServerScriptService), a **LocalScript** (client side, in StarterPlayerScripts) or a **ModuleScript** (in ReplicatedStorage, run when something calls `require`). Switch one off to leave it out of the next run |
| Run, Pause, Resume, Stop, Restart | Run starts the world and every script that is switched on. Pause freezes scripts and the world's clock. Stop ends everything, including scripts that are waiting or stuck in a loop, and runs `game:BindToClose` callbacks first |
| Editor | Luau colouring, a syntax check as you type with the line number, and suggestions: services inside `GetService("`, classes inside `Instance.new("`, enum items after `Enum.X.`, members after `.` or `:`. Tab takes a suggestion, Esc closes the list |
| Output | `print`, `warn` and errors with a timestamp, the script name, line and a stack trace. Filter by level, copy, clear |
| Command bar | Runs one line of Luau in the running world, e.g. `workspace.Gravity = 50` or `print(#workspace:GetChildren())` |
| Explorer | The live Instance tree, with the properties, attributes and tags of the Instance you pick, plus counts of instances, running scripts, connections, waiting tasks and memory |
| Preview | A drawing of the world from the current camera, with ScreenGui objects on top. Click it to play in it: WASD or the left stick to walk, Space or A to jump, hold the right mouse button or use the right stick to turn, I and O to zoom |
| Examples | Starter scripts, including the `game:GetService` and `Players.LocalPlayer` example that used to be on the Scripts tab |

Scripts are saved in `%APPDATA%\Padloom\emulation.json`.

## What is emulated

- **Script types:** Script, LocalScript, ModuleScript, with `script`, `script.Parent`, `script.Name`, and `require` (cached, one return value, cyclic requires reported).
- **Services:** Players, Workspace, ReplicatedStorage, ServerStorage, ServerScriptService, RunService, UserInputService, TweenService, Lighting, SoundService, HttpService, DataStoreService, MemoryStoreService, TeleportService, MarketplaceService, CollectionService, PathfindingService, PhysicsService, ContextActionService, ProximityPromptService, StarterGui, TextChatService, Teams, Debris, GuiService, StarterPlayer, ReplicatedFirst, ContentProvider, LocalizationService, TextService, HapticService.
- **Instances:** the tree methods (`FindFirstChild`, `WaitForChild`, `GetDescendants`, `IsA`, `Clone`, `Destroy`, ...), attributes, tags, `Changed`, `GetPropertyChangedSignal`, `ChildAdded`, `AncestryChanged`, `Destroying` and the rest; parts, models, humanoids, cameras, tools, seats, welds, values, sounds, animations, proximity prompts and the common GUI classes.
- **Player and character:** `Players.LocalPlayer`, `PlayerAdded`, `CharacterAdded`, a character with Humanoid and HumanoidRootPart, health, damage, death and respawn, walking, jumping, humanoid states, `MoveTo`.
- **Events and remotes:** `Connect`, `Once`, `Wait`, `Disconnect`; RemoteEvent, UnreliableRemoteEvent, RemoteFunction, BindableEvent, BindableFunction. Each method is checked for the side it may be called from (`FireServer` only from a LocalScript, and so on).
- **Scheduling:** `task.wait`, `spawn`, `defer`, `delay`, `cancel`, plus `wait`, `spawn`, `delay`, `tick`, `time`, and the RunService events in their frame order at 60 frames per second.
- **Data types:** Vector2, Vector3, Vector2int16, Vector3int16, CFrame, Color3, BrickColor, UDim, UDim2, Rect, Region3, Ray, RaycastParams, RaycastResult, OverlapParams, TweenInfo, NumberRange, NumberSequence, NumberSequenceKeypoint, ColorSequence, ColorSequenceKeypoint, PhysicalProperties, Random, DateTime, Font, Axes, Faces, Enum.
- **Language and libraries:** real Luau, so type annotations, type aliases, generics, unions and intersections, compound assignment, string interpolation, `continue`, and `math`, `string`, `table`, `coroutine`, `utf8`, `os`, `bit32`, `buffer`, `debug` (`traceback` and `info`).

## What is different from Roblox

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

These are Padloom additions, not Roblox APIs. They send real input, under the same rule:
`VirtualInputManager`, `VirtualUser`, and the globals `mouse1click`, `mouse1press`, `mouse1release`,
`mouse2click`, `mouse2press`, `mouse2release`, `mousemoverel`, `mousemoveabs`, `mousescroll`,
`keypress`, `keyrelease`. `HapticService` drives the real controller's rumble motors.

## Safety

- Each session is a fresh Luau state. Scripts get their own environment, cannot reach files, the network, other programs or Padloom's own settings, and cannot load code from text.
- A task that runs for 10 seconds without yielding is ended with `Script timeout: exhausted allowed execution time`. The other scripts keep running and Padloom stays responsive, because scripts run on their own thread.
- A session may use up to 512 MB of memory; past that, allocation fails with an error instead of taking the machine down.
- Stop always works, including on a script that is in a tight loop.

## Runtime notes

- **Luau engine.** Padloom's script engine is Luau (through `mlua`), compiled into the app; nothing extra needs installing. This applies to the Scripts tab as well, which used to run Lua 5.4. Scripts there keep working, with these differences: no `goto`, no integer subtype (`math.type` and `math.tointeger` are provided as shims), and bitwise work goes through `bit32` instead of the `&`, `|`, `~`, `<<`, `>>` operators.
- **Compatibility layer.** Everything Roblox-shaped is written in Luau on top of a few Rust primitives, in `src/emulation/*.luau`, and loaded in the order core, types, instance, services, input, world. `src/emulation.rs` owns the session thread, the watchdog, logging and the links to real input.

## Tests

`cargo test emulation` runs the suite: `src/emulation/tests/*.luau` exercises each listed feature
inside a session with a virtual clock and fake input, and `src/emulation/tests.rs` covers start, stop,
pause, the watchdog, sandboxing, error messages, the command bar, explorer and preview. Not covered by
automated tests: real controller input and rumble, and sending real input through the extras above.
