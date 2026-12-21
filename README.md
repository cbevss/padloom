<p align="center"><img src="assets/padloom-icon.png" width="96" alt="Padloom icon"></p>

# Padloom

A lightweight Windows app that maps game controllers to keyboard and mouse. It was written from scratch to match AntiMicroX's feature set, with a cleaner UI. It shares no code with AntiMicroX.

It's one native exe of about 5 MB with no runtime to install, and it updates itself.

![Padloom: the Controller tab](assets/screenshot.png)

| Keyboard & mouse | Overlay |
|---|---|
| ![Keyboard & mouse tab](assets/screenshot-keyboard-mouse.png) | ![Overlay tab](assets/screenshot-overlay.png) |

![Execution tab: scripts in several languages, with the Roblox simulation running](assets/screenshot-execution.png)

## Download

Each [release](https://github.com/cbevss/padloom/releases/latest) has two files. Download **`PadloomSetup.exe`** (the installer) and run it. `Padloom.exe` is the app on its own, if you'd rather not install. It installs for your account into `%LOCALAPPDATA%\Programs\Padloom` with Start Menu and optional Desktop shortcuts, and it doesn't need admin rights.

If you already have an older Padloom (an installed copy or a `Padloom.exe` you downloaded), setup finds it in your Downloads, on your Desktop, next to the installer, or wherever it's running from. It closes the old copy, installs the new one and deletes the old download. Your profiles, macros and settings are kept. Uninstall from **Settings → Apps → Installed apps**.

When a new version is out, an **Update now** button appears in the sidebar. The download is checked against the release's SHA-256 before it replaces the exe. You can turn automatic checks off in Settings.

## Features

| Area | What it does |
|---|---|
| Controller view | Draws the controller you plugged in: Xbox, DualSense (PS5), DualSense Edge, DualShock 4 (PS4), Switch Pro, 8BitDo Ultimate 2C or GameSir Cyclone 2, with matching button names. Pressed buttons flash inside their own outline |
| Controller pictures | Use your own picture for any model, from a file or a link, with optional background removal. Mark the buttons once and presses light up on it, in the Controller tab and the overlay |
| Battery | Shows the battery of wireless mice, keyboards, headsets and controllers, found by themselves: Logitech, Razer, SteelSeries, HyperX, Corsair, ASUS, PlayStation, Xbox, Switch Pro, Bluetooth devices and more. A device is only asked for its level after you allow its brand. An optional dock of battery rings sits at the side of the screen and hides for full-screen apps. A device that isn't read has a link that opens a filled-in report |
| Binding | Click a key field, then press any key or mouse button. A rebind can have a switch key that turns it on and off, and a key that turns its turbo on and off |
| Discord | Shows on your Discord profile that you are playing a game with Padloom, with a score you keep by hotkey, or a status of your own with your pictures, lines and up to two link buttons. Mutes and deafens Discord from a controller button, through keybinds you record in Discord |
| Button setup | Press each button once so every one registers, including the PS button, touchpad and mute |
| Overlay | A floating, transparent, always-on-top controller overlay for streaming, with no taskbar button of its own. Drag to move, drag edges to resize, and lock it to make it click-through. Pick the model, background (transparent, dark, green, magenta), press colour and opacity |
| Game macros | Ready-made macros: Rocket League quick chat and an offline-practice Horse Dash, GTA V Story Mode cheats, Skyrim and Minecraft commands, Stardew Valley animation cancel, Windows capture shortcuts |
| Execution | Write and run scripts in Luau, Python, JavaScript, PowerShell, Lua and game console languages. Each script runs where you choose: sandboxed in Padloom, as a program on this PC, in a simulated Roblox world, or in a real game through its own scripting interface (Minecraft, Factorio and Source servers over RCON, your own Roblox place through Open Cloud). Several can run at once, with a console, run manager, history, limits and permissions. Languages and game adapters are added with manifest files. Details and limitations are in [docs/execution.md](docs/execution.md) |
| Buttons | Each button maps to any number of keys, mouse buttons, wheel, mouse moves, typed text, programs, macros or set switches |
| Behaviors | Toggle, turbo (1–30 per second), long press with a separate action list |
| Triggers | Adjustable activation point, plus a second stage on full pull |
| Sticks | Keys (4-way or 8-way), mouse (5 curves, speed, acceleration), scroll, spring (absolute cursor) |
| Sets | 8 per profile, switched by hold, toggle or switch; copy one set to another |
| Macros tab | A library of named macros: a step builder with drag-to-reorder, mouse hold and release steps, repeat sections (a number of times, while held, or until stopped, nestable), live recording with timing, 3-second test playback, Simplify, a repeat count. Trigger a macro from a controller button or a keyboard/mouse key. Stop all, optional repeat and run-time limits, and held keys are always released when a macro stops |
| Profile files | Export to `.padloom` (with the macros it uses, button setup and auto-switch rules, each optional) or AntiMicroX `.amgp`. Import takes either; double-click a `.padloom` file to import it |
| Auto-switch | A per-app profile follows the foreground exe |
| App | Custom title bar and scroll bars, tray icon, start in tray, minimize and close to tray, launch at sign-in, polling from 125 to 1000 Hz |

On PlayStation controllers, the touchpad click and the mute button aren't named by Windows. Select the button, click **Learn button** and press it once.

If Windows doesn't list a connected PlayStation controller, Padloom reads it directly instead (DualSense, DualSense Edge and the newer DualShock 4).

### PlayStation vibration and triggers

Over USB, Padloom can pass a game's vibration from the virtual controller to a DualSense or the newer DualShock 4, and give a DualSense's L2 and R2 a trigger effect: resistance, a gun-like click, a buzz, or shaking along with the game. Both are in Settings, with adjustable intensity. Trigger effects are off by default and are made by Padloom; games can't send their own through the virtual controller. To get a game's own PS5 trigger effects, turn off the virtual controller and Padloom's trigger effects, and play a game that supports the DualSense on PC.

### AntiMicroX compatibility

Import reads `<gamecontroller>` profiles: buttons, d-pad, triggers, sticks, keyboard and mouse slots, turbo, toggle, set select, hold, pause, text and execute slots. Anything Padloom can't represent, such as paddles, stick diagonals or unusual slot types, is listed after the import instead of being dropped silently. Export writes the same format. Full-pull trigger stages, spring radius and scroll speed have no AntiMicroX equivalent, so they aren't exported, and Padloom tells you when that happens.

## Build

```powershell
cargo build --release
cargo test
```

You need Rust stable with the MSVC toolchain, plus the Visual Studio Build Tools and the Windows SDK. The SDK's `rc.exe` embeds the icon.

## Releasing

```powershell
.\release.ps1 -Version 1.2.0 -Notes "What changed"
```

The script bumps the version, commits, tags and pushes. GitHub Actions then runs the tests, builds the app and `PadloomSetup.exe` (which embeds that exact app build), and creates the GitHub release with two files: the installer and `Padloom.exe`. Each step shows live on the repository's Actions tab, under the Release workflow ([.github/workflows/release.yml](.github/workflows/release.yml)). Running copies update from `Padloom.exe` and verify it against the SHA-256 GitHub publishes for it.

"Run workflow" on the Actions tab does a trial run: it tests and builds without publishing, and attaches the built files to the run. `.\release.ps1 -Version 1.2.0 -Local` builds and publishes from this PC instead.

## Command line

| Flag | Effect |
|---|---|
| `--minimized` | Start in the tray (this launch only) |
| `--import-picture <model> <image> [marks.json]` | Set a controller picture from the command line (models: dualsense, dualsense-edge, dualshock4, xbox, switch-pro) |
| `--import <file>` | Import a `.padloom` or `.amgp` file, handing it to the running copy if there is one |
| `--uninstall [--quiet]` | Remove an installed copy (what Apps & Features runs) |
| `--check-update` | Print whether a newer release exists |
| `--battery [listen]` | Print one battery reading; `listen` asks no device anything |
| `--hardware-report [keyboard\|mouse\|controller]` | Print what a "not recognised" report would say, without opening the browser |
| `--update-now [--no-relaunch]` | Download, verify and install the latest release without opening the window |
| `--export-icon <file.png>` | Write the 512 px icon |
| `--snapshot <file.png> <view>` | Render a page off screen with input off, then exit. Views: `controller`, `stick`, `trigger`, `kbm`, `battery`, `profiles`, `macros`, `scripts`, `execution`, `games`, `overlay`, `auto`, `settings`; add `-ps`, `-ps4` or `-nin` for other controllers |

Setup supports `PadloomSetup.exe /S` (silent install; add `--launch` to start Padloom afterwards) and `--scan` (list what it would replace).

## License

Padloom is free software under the GNU Affero General Public License, version 3 or later (see `LICENSE`). Versions up to 1.35.0 were released under the MIT licence.

The battery feature is a Rust port of [Joule](https://github.com/DillanCidral/Joule) by Dillan Cidral (AGPL-3.0). `NOTICE.md` lists it and the projects whose protocol notes it builds on.
