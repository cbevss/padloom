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
| Battery | Shows the battery of wireless mice, keyboards, headsets and controllers, found by themselves: Logitech, Razer, SteelSeries, HyperX, Corsair, ASUS, PlayStation, Xbox, Switch Pro, Bluetooth devices and more. A device is only asked for its level after you allow its brand. An optional dock of battery rings sits at the side of the screen and hides for full-screen apps. A device that isn't read has a link that opens a filled-in report |
| Binding | Click a key field, then press any key or mouse button. A rebind can have a switch key that turns it on and off, and a key that turns its turbo on and off. With the virtual controller on, a rebind can also send the button itself, so Square bound to O presses both |
| Discord | Shows on your Discord profile that you are playing a game with Padloom, with the score: given by Counter-Strike 2, Dota 2, League of Legends and Rocket League (with its clock and overtime) through their official feeds, by Rainbow Six Siege in the replay it saves as each round ends (with Match Replay on), and for other games read off the spots of the screen you mark (each team's number, and the game's clock with its overtime if you want that shown too, in as many as six places when the game shows its score in more than one, watched live or looked at every so often), or a status of your own with your pictures, lines and up to two link buttons. Every game has its own settings, picked from a list of the games on this PC, and opening a game brings up its settings by itself; games with an official feed never ask for a picture, and Siege only for its clock. Mutes and deafens Discord from a controller button with Discord's own Ctrl+Shift+M and Ctrl+Shift+D |
| Siege tracker | A Tracker tab for Rainbow Six Siege, shown once Siege is installed or running: your rank and rank points, season totals, the last day, finished matches with both teams and your own round-by-round report, operators, maps, the ranked leaderboard, and a search box at the top for any player, with Claim profile to say which one is you. A Home tab greets you with the season beside the one before and day-by-day charts, and a My Profile tab has your ranks, seasons and the latest matches under the day they were played, in a dense look of its own with rings, bars and sortable tables, each operator with their own icon and each rank with the game's own badge for its season, from the 2015 ladder to Ranked 3.0 and Legend Division. Right after a match's last round a card in the corner of the screen shows whether you won, your K/D, damage, first kills, clutches, your part in the team's kills and more. Padloom works all of that out on this PC, from the replay Siege saves after each round (Match Replay has to be on in Siege), so it waits for nothing; rank points aren't in there and are on My Profile a little later. Everything else in the tab comes from [stats.cc](https://stats.cc) through padloom.app, a minute or two after a match ends; nothing is read from the game. Every page can be narrowed down by season, playlist, map and time, has its own way back and forward, and a Live Match tab shows the match being played on the same scoreboard as the one over the game. Rank points are also noted day by day in a file on this PC, for a line that reaches back further than the listed matches |
| Match cards | When a match ends your stats come up in the corner of the screen, and a small strip shows them during the match after each goal or round (or always, or never). Rocket League, Counter-Strike 2, Dota 2 and League of Legends give the figures through their official feeds: goals, shots and how many went in, saves, demos, average boost and speed, K/D, headshots, gold, creep score and more. For other games Padloom looks for the scoreboard on screen, finds your name and reads your row. The game isn't touched and nothing is saved or sent. Rainbow Six Siege has its own card, with fifteen figures of the whole match, worked out from what the game keeps of it on this PC |
| Siege over the game | Three panels over Rainbow Six Siege, each switched on, placed and set up by itself: a damage report at the right after each round, the scoreboard while Tab is held, and the whole tracker in a window on F2, with your home, leaderboards, profiles, search and the match being played. A short warning comes up as well when your own team's defuser has been left on the ground, where a live log of the match is kept on the PC. They make way for one another, the mouse goes straight through the first two while you play until you press the middle mouse button to use it on them (press it again, or let go of the scoreboard's key, and it is the game's again), and every key can be another key, a mouse button or a controller button, pressed, held or switched. A Settings tab in the tracker, in the app and over the game alike, has everything there is to choose, with a search over all of it, a picture of what a change does, sets of settings to switch between, and a mode to drag the panels to where you want them |
| Siege damage report | Comes up once when a round ends and goes when the next one starts, or after the last round when you leave the match: who you hurt on the left and who hurt you on the right, each player once however often you met, the damage each way, the kills and how much of your damage went into them, with the whole lobby and the round as it went on pages of their own, and every earlier round of the match in a list. Pointing at a fight opens it beside the report: who hit first, both players' health as it went, every hit, and a body with the parts that were hit. Alt+N opens and closes it. It is worked out from the replay Siege saves as each round ends (Match Replay has to be on in Siege); where the stats.cc app's overlay runs on the PC, the log it keeps there is read as well, for the gun, the distance, the room and the part of the body each hit landed on |
| Siege scoreboard | Hold Tab in Rainbow Six Siege and both teams come up: the operators banned on each side, everyone's score, kills, deaths and assists, first kills and first deaths, kills and damage a round, rounds survived, rounds won alone against several, rank this season, highest rank and ping, every round so far, and how each team does on average this season. A second page has careers instead: level, rank, win rate, K/D, kills a match and headshots in the playlist you pick. It goes the moment the key is let go of, and outside a match it only says that no game was detected. By a player's name it also says who queued up together, how often you have played with or against them, and a note of your own, written on their page in the Tracker tab. With the mouse on it, a click on a player opens the application overlay on their full profile. A player who is dead is crossed out in red, as on Siege's own scoreboard, and pointing at an operator shows whom that player has played this match and how it went. Which columns there are, in what order and how wide is up to you. It is worked out from the replay Siege saves as each round ends (Match Replay has to be on), so it stands as of the last round; where the stats.cc app's overlay runs on the PC, the log it keeps there is read as well, and the scoreboard then follows the round being played, with each ban as it is made and your party as the game has it. An opponent's operator stays blank until the game has shown it. For ranks and averages the account IDs of the match's players go to padloom.app, which asks [stats.cc](https://stats.cc) about them when you first open the scoreboard in a match; players who hide their name are left out. Your notes and whom you have met stay in files on this PC |
| Claiming a profile | Your own Siege profile can be claimed, so that nobody else can call it theirs. You sign in to Padloom with Discord, open your profile, press Claim profile and send a friend request on Ubisoft to the account Padloom names. Padloom's server sees the request, knows by the account's own ID that the profile is yours, and declines the request again. Your Ubisoft password is never asked for. A claimed profile can be let go of at any time. It says that Padloom has checked it, and is no mark of Ubisoft's |
| Playing with Padloom | The two rings of Padloom's logo, beside the names of players in your match who are using it as well. It needs no account and shows for everybody who has the damage report, the scoreboard or the application overlay turned on; it goes when all three are off, or when Padloom or Siege is closed. A profile somebody has claimed is only shown when its owner is signed in. For this, Padloom sends Siege's own IDs of the match and its players to padloom.app while you play, and only players in the same match are told. It is forgotten after 45 seconds; for a claimed profile, which match you are in is noted until you leave it, or for three hours at most |
| Streamer mode | One switch, or a key, for the panels over the game: names become You and Player 1 to 10, with no pictures, match IDs, linked accounts or people met, and with ranks, careers or your whole profile left out as well if you like. The other settings stay as they were |
| Clips | Records your game while it is the window in front and saves the last 15 seconds to 2 minutes at a key or controller button, or records in full between two presses. With the PC's sound, your microphone as a sound track of its own if you want it, and Discord as another when somebody was heard on it, at 720p to the screen's own size, 30 or 60 frames a second. Clips are MP4 files in your Videos folder and never leave the PC; the Clips page lists them by day, searched and sorted by game, and the picture on each runs through the clip as the pointer moves across it. It can also save a clip by itself when your side of the score goes up, and marks those moments on the clip. Off until you switch it on. One click copies a clip to the clipboard, or makes a copy under 10 MB for Discord |
| Clip editor | Opens a clip on a timeline with its pictures, its sound and the moments you scored. Split it, take parts out and put them back, drag the ends, and play any part from a quarter to four times its speed. Frame it for phones (9:16, 1:1, 4:5) by cropping or with blurred edges, zoom in, adjust the colours, put text over it, mute the game, Discord or the microphone in one clip and keep the rest, or set how loud each is, add music and fades, and join several clips into a montage. Undo goes all the way back, an unfinished edit is kept for next time, and every edit is saved as a new clip, so the original stays as it was |
| Captions on clips | What you say in the microphone, written over the clip with the word being said lit up. Type over anything that is wrong: Padloom learns how that word sounds when you say it, puts it right in the rest of the clip, and knows it in the next one. Drag the captions anywhere, and pick their size, style and colour. They are written on your PC by a speech model (whisper.cpp) that Padloom downloads from Hugging Face once, when you ask it to; what you say is never sent anywhere, and the learned words are kept in `%APPDATA%\Padloom\voice.json`. Can be switched off |
| Controller on clips | Your controller, or your keyboard and mouse, drawn over the clip with everything you pressed. It is never on screen while you play: the presses are written to a small file on your PC as the clip is recorded, and the editor draws them, where you drag and size them as you like. Only the keys of the layout you pick are kept, the gaming half of the keyboard unless you choose more. Can be switched off |
| Motion aiming | Aim by turning a DualSense or DualShock 4: always, while a button is held, or unless it is held. Sensitivity, up-and-down share, yaw, roll or both, a steadying threshold and inverts, set per configuration |
| Languages | English, Spanish, Brazilian Portuguese, French, German, Russian, Simplified Chinese, Japanese and Korean. Padloom follows Windows' language, or the one picked in Settings. A text with no translation yet is shown in English |
| Light bar | Any colour per configuration on PlayStation controllers, over a cable or Bluetooth, with 22 effects: breathing, rainbow, colour shift, fire, aurora, ones that react to your buttons, triggers and stick, to the PC's sound or to the screen, and more. A red pulse while a controller's battery is low |
| Guided start | The first time Padloom opens it walks you through connecting a controller and starting from a ready profile for one of your games |
| Trigger feel | A configuration can have its own DualSense trigger effects, so the triggers change with the configuration |
| Notes on screen | A small banner over the game when a clip is saved, a configuration is switched to, or a radial menu is pointing at something. It never takes the keyboard or mouse |
| Overlay | A floating, transparent, always-on-top controller overlay for streaming, with no taskbar button of its own. Drag to move, drag edges to resize, and lock it to make it click-through. Pick the model, background (transparent, dark, green, magenta), press colour and opacity |
| Game macros | Ready-made macros: Rocket League quick chat and an offline-practice Horse Dash, GTA V Story Mode cheats, Skyrim and Minecraft commands, Stardew Valley animation cancel, Windows capture shortcuts |
| Scripts | Lua scripts written the way Logitech G Hub ones are, with controller events on top. A Basic tab to write and edit one script, and an Advanced tab that lists every saved script with its own Run button, which can be bound to a key, mouse button, controller button or trigger. Any number run at once, each on its own thread: one that fails or runs out of memory stops alone, and a key two scripts hold is let go only when the last one releases it |
| Chords | Two buttons pressed together do something of their own (left bumper with A, say), per configuration. Hold one and press the other, or press both at once |
| Test | What your controller sends beside what games receive after rebinds, with the keys Padloom is holding; stick health (drift with the dead zone that hides it, how round the stick's reach is, how often the controller reports); and counts of presses and time played per game, kept on this PC only |
| What's new | The first time a new version runs, its release notes are shown once |
| Synced folder | Profiles can also be kept in a folder inside OneDrive, Dropbox or Google Drive, so every PC that picks the same folder has them. The newer copy wins, and a profile deleted on one PC is deleted on the others |
| Browser source | The controller as a web page with a see-through background for OBS, served from this PC only (127.0.0.1) |
| Execution | Write and run scripts in Luau, Python, JavaScript, PowerShell, Lua and game console languages. Each script runs where you choose: sandboxed in Padloom, as a program on this PC, in a simulated Roblox world, or in a real game through its own scripting interface (Minecraft, Factorio and Source servers over RCON, your own Roblox place through Open Cloud). Several can run at once, with a console, run manager, history, limits and permissions. Languages and game adapters are added with manifest files. Details and limitations are in [docs/execution.md](docs/execution.md) |
| Buttons | Each button maps to any number of keys, mouse buttons, wheel, mouse moves, typed text, programs, macros or set switches |
| Behaviors | Toggle, turbo (1–30 per second), long press and double-tap, each with a separate action list |
| Triggers | Adjustable activation point, plus a second stage on full pull |
| Sticks | Keys (4-way or 8-way), mouse (5 curves, speed, acceleration), scroll, spring (absolute cursor), flick stick (point the stick to turn that way) and a radial menu of 8 actions. The curve is drawn with a live dot, and a drift test measures a resting stick and sets its dead zone |
| Sets | 8 per profile, switched by hold, toggle or switch; copy one set to another |
| Macros tab | A library of named macros: a step builder with drag-to-reorder, mouse hold and release steps, repeat sections (a number of times, while held, or until stopped, nestable), live recording with timing, 3-second test playback, Simplify, a repeat count. Trigger a macro from a controller button or a keyboard/mouse key. Stop all, optional repeat and run-time limits, and held keys are always released when a macro stops |
| Profile files | Export to `.padloom` (with the macros it uses, button setup and auto-switch rules, each optional) or AntiMicroX `.amgp`. Import takes either, and DS4Windows `.xml` profiles (keys, mouse buttons, toggles and dead zones); double-click a `.padloom` file to import it. A profile can also be copied as a share code, one line of text to paste to a friend, and Settings backs up and restores everything to one file |
| Starter profiles | Profiles lists the Steam and Epic games installed on the PC and makes a starting profile for one: a shooter, action or driving layout, switched to by itself when the game starts |
| Shared profiles | Profiles other people have offered, listed in the app and on the website, added with one click. The list is fetched only when you ask for it. Export has a button to offer one of yours |
| Auto-switch | A per-app profile follows the foreground exe, and can bring its own configuration with it, light bar and trigger feel included |
| App | Custom title bar and scroll bars, tray icon, start in tray, minimize and close to tray, launch at sign-in |
| Overclocking | Reads the controller 125, 250, 500 or 1000 times a second, and shows how many readings it really gets from yours |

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

## Command line

| Flag | Effect |
|---|---|
| `--minimized` | Start in the tray (this launch only) |
| `--import <file>` | Import a `.padloom` or `.amgp` file, handing it to the running copy if there is one |
| `--uninstall [--quiet]` | Remove an installed copy (what Apps & Features runs) |
| `--check-update` | Print whether a newer release exists |
| `--battery [listen]` | Print one battery reading; `listen` asks no device anything |
| `--hardware-report [keyboard\|mouse\|controller]` | Print what a "not recognised" report would say, without opening the browser |
| `--update-now [--no-relaunch]` | Download, verify and install the latest release without opening the window |
| `--export-icon <file.png>` | Write the 512 px icon |
| `--snapshot <file.png> <view>` | Render a page off screen with input off, then exit. Views: `controller`, `stick`, `trigger`, `kbm`, `battery`, `test`, `profiles`, `macros`, `scripts`, `execution`, `games`, `overlay`, `auto`, `settings`; add `-ps`, `-ps4` or `-nin` for other controllers |

Setup supports `PadloomSetup.exe /S` (silent install; add `--launch` to start Padloom afterwards) and `--scan` (list what it would replace).

## License

Padloom is free software under the GNU Affero General Public License, version 3 or later (see `LICENSE`). Versions up to 1.35.0 were released under the MIT licence.

The battery feature is a Rust port of [Joule](https://github.com/DillanCidral/Joule) by Dillan Cidral (AGPL-3.0). `NOTICE.md` lists it and the projects whose protocol notes it builds on.
