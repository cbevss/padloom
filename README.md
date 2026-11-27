<p align="center"><img src="assets/padloom-icon.png" width="96" alt="Padloom icon"></p>

# Padloom

A lightweight Windows app that maps game controllers to keyboard and mouse. It was written from scratch to match AntiMicroX's feature set, with a cleaner UI. It shares no code with AntiMicroX.

It's one native exe of about 5 MB with no runtime to install, and it updates itself.

![Padloom](assets/screenshot.png)

## Download

Get `Padloom.exe` from the [latest release](https://github.com/cbevss/padloom/releases/latest) and run it. It doesn't need an installer or admin rights.

When a new version is out, an **Update now** button appears in the sidebar. The download is checked against the release's SHA-256 before it replaces the exe. You can turn automatic checks off in Settings.

## Features

| Area | What it does |
|---|---|
| Controller view | Draws the real controller you plugged in: Xbox, DualSense (PS5), DualShock 4 (PS4) or Switch Pro, with matching button names. Pressed inputs light up live |
| Binding | Click a key field, then press any key or mouse button |
| Buttons | Each button maps to any number of keys, mouse buttons, wheel, mouse moves, typed text, programs, macros or set switches |
| Behaviors | Toggle, turbo (1–30 per second), long press with a separate action list |
| Triggers | Adjustable activation point, plus a second stage on full pull |
| Sticks | Keys (4-way or 8-way), mouse (5 curves, speed, acceleration), scroll, spring (absolute cursor) |
| Sets | 8 per profile, switched by hold, toggle or switch; copy one set to another |
| Macros tab | A library of named macros: a step builder with drag-to-reorder, live recording with timing, 3-second test playback, Simplify, a repeat count. Bind one with Add action, then Saved macro |
| AntiMicroX files | Import and export `.amgp` layouts (game controller profiles) |
| Auto-switch | A per-app profile follows the foreground exe |
| App | Tray icon, close to tray, start minimized, launch at sign-in, polling from 125 to 1000 Hz |

On PlayStation controllers, the touchpad click and the mute button aren't named by Windows. Select the button, click **Learn button** and press it once.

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

The script bumps the version, runs the tests, builds, writes `Padloom.exe.sha256`, tags the commit, pushes, and creates the GitHub release that running copies update from.

## Command line

| Flag | Effect |
|---|---|
| `--minimized` | Start in the tray |
| `--check-update` | Print whether a newer release exists |
| `--update-now [--no-relaunch]` | Download, verify and install the latest release without opening the window |
| `--export-icon <file.png>` | Write the 512 px icon |
| `--snapshot <file.png> <view>` | Render a page off screen with input off, then exit. Views: `controller`, `stick`, `trigger`, `profiles`, `macros`, `auto`, `settings`; add `-ps`, `-ps4` or `-nin` for other controllers |

## License

MIT
