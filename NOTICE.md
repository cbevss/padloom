# Notices

Padloom is Copyright (C) 2026 cbevss and is licensed under the GNU Affero General Public
License, version 3 or later (see `LICENSE`). Versions up to 1.35.0 were released under the MIT
licence.

Padloom comes with no warranty. You may share and change it under the terms of that licence; the
source code is at https://github.com/cbevss/padloom.

## Joule

The battery feature (`src/battery/`, the Battery page and the battery dock) is a Rust port of
**Joule** (https://github.com/DillanCidral/Joule) by Dillan Cidral, licensed under AGPL-3.0. Its
design, reading rules, device tables and provider code were translated from Joule's C# source.
Each ported file names the Joule file it came from.

## Data carried over with Joule

- **Razer mouse model table** (`src/battery/providers/razer.rs`): from razer-battery-report
  (https://github.com/xzeldon/razer-battery-report), generated from OpenRazer.
  Copyright 2024 Timofey Gelazoniya. MIT License (text below).
- **Razer keyboard model table**: transaction id, interface and wait time per model come from
  OpenRazer (https://github.com/openrazer/openrazer), `driver/razerkbd_driver.c`,
  GPL-2.0-or-later.
- **Model tables from OpenMouse** (Attack Shark, ATK/Compx, Keychron and the other brands in
  `chinese_brands.rs`, `compx.rs`, `attack_shark.rs`, `incott.rs`): from OpenMouse
  (https://github.com/OpenMouse-Project/mouse-protocol). Copyright (C) 2026 OpenMouse-Project.
  AGPL-3.0-or-later.

## gilrs-core

`vendor/gilrs-core/` is a copy of gilrs-core 0.6.8 (https://gitlab.com/gilrs-project/gilrs) by Mateusz
Sieczko and other GilRs developers, licensed under Apache-2.0 or MIT; Padloom uses it under the MIT
License (text below). It was changed so that how often controllers are read can be set: the changes
are in `src/platform/windows_wgi/gamepad.rs` and `src/lib.rs`, marked "for Padloom". Its example was
left out.

## Protocol references

As in Joule, only the **format** of each battery protocol is used from these projects.

| Project | Used for | Licence |
|---|---|---|
| [Solaar](https://github.com/pwr-Solaar/Solaar) | Logitech HID++ and the receiver list | GPL-2.0-or-later |
| [OpenRazer](https://github.com/openrazer/openrazer) | Razer feature report | GPL-2.0-or-later |
| [HeadsetControl](https://github.com/Sapd/HeadsetControl) | Logitech, SteelSeries, HyperX and Corsair headsets | GPL-3.0 |
| [Linux hid-hyperx patch](https://lkml.rescloud.iu.edu/2611.3/03064.html) | HyperX Cloud Alpha Wireless reply format | GPL-2.0-or-later |
| [OpenLinkHub](https://github.com/jurkovic-nikola/OpenLinkHub) | Corsair Slipstream | GPL-3.0 |
| [rivalcfg](https://github.com/flozz/rivalcfg) | SteelSeries mice | WTFPL |
| [hyperx_pulsefire_dart_reverse_engineering](https://github.com/santeri3700/hyperx_pulsefire_dart_reverse_engineering) | HyperX Pulsefire Dart | CC0-1.0 |
| [RazerNariBatteryLevel](https://github.com/Modzeleczek/RazerNariBatteryLevel) | Razer Nari (format of the reply only) | no licence stated |
| [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol) | Attack Shark, Compx and the other brands | AGPL-3.0-or-later |
| [sanshoku](https://github.com/ushineko/sanshoku) | AULA F75 battery report | MIT |
| [Linux hid-nintendo](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-nintendo.c) | Switch Pro Controller battery byte | GPL-2.0 |
| [Wireless-Device-Battery-Monitor](https://github.com/oissevalt/Wireless-Device-Battery-Monitor) | 8K Wireless Receiver (`372E:106C`) framing and battery command | GPL-3.0 |

## Rainbow Six Siege match replays

`src/replay.rs` reads the match replays Siege saves. What the files look like, and the numbers the
game gives its maps and kinds of match, were learnt from
[r6-dissect](https://github.com/redraskal/r6-dissect), Copyright (c) 2022 Benjamin Ryan. MIT License
(text below). No code was carried over.

## MIT License

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Rainbow Six Siege rank badges

The rank badges in `assets/ranks` and the reference sheets in `tools/rank-sheets` are artwork
from Tom Clancy's Rainbow Six Siege, which belongs to Ubisoft Entertainment. They are not covered
by Padloom's licence. The sheets credit stats.cc and Tracker Network as where the artwork was
gathered from. Padloom is not affiliated with or endorsed by Ubisoft. The badges are cut from the
sheets by `examples/extract_ranks.rs`; none is redrawn.
