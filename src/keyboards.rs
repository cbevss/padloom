//! Knows keyboards and works out which one is plugged in, the way `mice` does for mice, so the
//! Keyboard & mouse page can show a picture of that keyboard and the overlay can draw its keys in
//! the same style.
//!
//! A keyboard's picture comes as three files in `assets/keyboards`: `<slug>.png` (realistic),
//! `<slug>.basic.png` (plain) and `<slug>.keys.json`, which says where each key is in the picture
//! and, optionally, how its keycaps look. See [`Plan`].

use crate::lighting::hid_paths;
use crate::mice::{ids, normalise, probe};
use crate::pack::{Packed, packed};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::Duration;

const LOGITECH: u16 = 0x046D;
const RAZER: u16 = 0x1532;
const CORSAIR: u16 = 0x1B1C;
const STEELSERIES: u16 = 0x1038;
const WOOTING: u16 = 0x31E3;
const KEYCHRON: u16 = 0x3434;
const ASUS: u16 = 0x0B05;

/// How the keyboard is shown on the Keyboard & mouse page (the overlay copies the keycaps).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum KeyboardLook {
    /// Padloom's own drawing, whatever keyboard is connected.
    Standard,
    /// The connected keyboard, drawn plainly.
    Basic,
    /// The connected keyboard as it really looks.
    #[default]
    Realistic,
}

/// How a keycap is drawn: by the overlay, and anywhere else Padloom draws keys itself.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct CapStyle {
    /// The keycap, its legend, and the legend while the key is lit.
    pub body: [u8; 3],
    pub label: [u8; 3],
    pub lit_label: [u8; 3],
    /// A raised face inside the cap, for sculpted keycaps. None is a flat cap.
    pub face: Option<[u8; 3]>,
    /// Corner rounding and the gap around each cap, as fractions of one key's width.
    pub round: f32,
    pub gap: f32,
}

impl CapStyle {
    /// Padloom's own grey keycaps.
    pub const PLAIN: CapStyle = CapStyle { body: [58, 60, 68], label: [190, 194, 205], lit_label: [20, 20, 24], face: None, round: 0.17, gap: 0.055 };

    fn tidy(mut self) -> Self {
        let fix = |v: f32, lo: f32, hi: f32, or: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
        self.round = fix(self.round, 0.0, 0.5, Self::PLAIN.round);
        self.gap = fix(self.gap, 0.0, 0.2, Self::PLAIN.gap);
        self
    }

    /// Reads a keycap style off a picture: the colour most of each key is, and the colour of what
    /// is printed on it. Rounding and spacing stay Padloom's own.
    pub fn sample(img: &image::RgbaImage, keys: &[KeyRect]) -> CapStyle {
        let (w, h) = (img.width() as f32, img.height() as f32);
        let mut px: Vec<[u8; 3]> = Vec::new();
        for k in keys {
            // The middle of the key, clear of its edges and its neighbours.
            let (x0, x1) = ((k.x + k.w * 0.25) * w, (k.x + k.w * 0.75) * w);
            let (y0, y1) = ((k.y + k.h * 0.25) * h, (k.y + k.h * 0.75) * h);
            let step = (((x1 - x0) * (y1 - y0) / 64.0).sqrt()).max(1.0);
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    if let Some(p) = img.get_pixel_checked(x as u32, y as u32).filter(|p| p[3] > 200) {
                        px.push([p[0], p[1], p[2]]);
                    }
                    x += step;
                }
                y += step;
            }
        }
        if px.is_empty() {
            return Self::PLAIN;
        }
        let median = |c: usize, of: &[[u8; 3]]| {
            let mut v: Vec<u8> = of.iter().map(|p| p[c]).collect();
            v.sort_unstable();
            v[v.len() / 2]
        };
        let body = [median(0, &px), median(1, &px), median(2, &px)];
        let far = |p: &[u8; 3]| (0..3).map(|c| (p[c] as i32 - body[c] as i32).abs()).sum::<i32>();
        let ink: Vec<[u8; 3]> = px.iter().filter(|p| far(p) > 110).copied().collect();
        let bright = body.iter().map(|c| *c as u32).sum::<u32>() > 380;
        // Enough of it to be the print rather than a stray highlight; otherwise whatever reads.
        let label = if ink.len() * 200 >= px.len() { [median(0, &ink), median(1, &ink), median(2, &ink)] } else if bright { [30, 30, 34] } else { [225, 227, 232] };
        CapStyle { body, label, ..Self::PLAIN }
    }
}

impl Default for CapStyle {
    fn default() -> Self {
        Self::PLAIN
    }
}

/// Where one key is in a picture: its virtual-key code, and its box as fractions of the picture's
/// width (x, w) and height (y, h).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct KeyRect {
    pub vk: u16,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// What a picture's `.keys.json` says: every key's place, and the keycap style of each version
/// (left out, it is read off the picture).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Plan {
    pub keys: Vec<KeyRect>,
    pub caps: Option<CapStyle>,
    pub caps_basic: Option<CapStyle>,
}

impl Plan {
    /// Reads a plan, dropping keys that aren't inside the picture or aren't keys at all.
    pub fn parse(json: &str) -> Result<Plan, String> {
        let mut plan: Plan = serde_json::from_str(json).map_err(|e| e.to_string())?;
        plan.keys.retain(|k| {
            let inside = [k.x, k.y, k.w, k.h].iter().all(|v| v.is_finite()) && k.x >= 0.0 && k.y >= 0.0 && k.w > 0.0 && k.h > 0.0 && k.x + k.w <= 1.001 && k.y + k.h <= 1.001;
            inside && (1..=0xFE).contains(&k.vk)
        });
        plan.caps = plan.caps.map(CapStyle::tidy);
        plan.caps_basic = plan.caps_basic.map(CapStyle::tidy);
        if plan.keys.is_empty() { Err("no keys".into()) } else { Ok(plan) }
    }
}

/// One keyboard's pictures, built into the app.
pub struct Pic {
    pub slug: &'static str,
    /// What it is called in the list of keyboards.
    pub name: &'static str,
    pub real: Packed,
    pub basic: Packed,
    pub keys: Packed,
}

/// For adding a keyboard: `kpic!("g915-tkl", "Logitech G915 TKL")` takes its three files from
/// `assets/keyboards`.
macro_rules! kpic {
    ($slug:literal, $name:literal) => {
        Pic { slug: $slug, name: $name, real: packed!("keyboards/", $slug, ".png"), basic: packed!("keyboards/", $slug, ".basic.png"), keys: packed!("keyboards/", $slug, ".keys.json") }
    };
}

/// Every picture built in, in the order they are listed for choosing.
pub static PICS: &[&Pic] = &[
    &kpic!("wooting-one", "Wooting One"),
    &kpic!("wooting-two", "Wooting Two"),
    &kpic!("wooting-two-lekker", "Wooting Two Lekker Edition"),
    &kpic!("wooting-two-he", "Wooting Two HE"),
    &kpic!("wooting-60he", "Wooting 60HE"),
    &kpic!("wooting-60he-plus", "Wooting 60HE+"),
    &kpic!("wooting-60he-v2", "Wooting 60HE v2"),
    &kpic!("wooting-80he", "Wooting 80HE"),
    &kpic!("wooting-80he-plus", "Wooting 80HE+"),
    &kpic!("wooting-80he-tenz-takeover", "Wooting 80HE TenZ Takeover"),
    &kpic!("wooting-uwu", "Wooting UwU"),
    &kpic!("razer-huntsman-v3-pro-tkl", "Razer Huntsman V3 Pro TKL"),
    &kpic!("razer-huntsman-v3-pro-mini", "Razer Huntsman V3 Pro Mini"),
    &kpic!("razer-huntsman-v3-pro", "Razer Huntsman V3 Pro"),
    &kpic!("razer-huntsman-mini", "Razer Huntsman Mini"),
    &kpic!("razer-huntsman-tournament-edition", "Razer Huntsman Tournament Edition"),
    &kpic!("razer-huntsman-v2-tkl", "Razer Huntsman V2 TKL"),
    &kpic!("razer-huntsman-v2", "Razer Huntsman V2"),
    &kpic!("razer-blackwidow-v4-pro", "Razer BlackWidow V4 Pro"),
    &kpic!("razer-blackwidow-v4-75", "Razer BlackWidow V4 75%"),
    &kpic!("razer-blackwidow-v3-tkl", "Razer BlackWidow V3 TKL"),
    &kpic!("razer-blackwidow-v3-mini-hyperspeed", "Razer BlackWidow V3 Mini HyperSpeed"),
    &kpic!("razer-deathstalker-v2-pro-tkl", "Razer DeathStalker V2 Pro TKL"),
    &kpic!("razer-deathstalker-v2-pro", "Razer DeathStalker V2 Pro · White"),
    &kpic!("logitech-g-pro", "Logitech G PRO"),
    &kpic!("logitech-g-pro-x", "Logitech G PRO X"),
    &kpic!("logitech-g-pro-x-tkl", "Logitech G PRO X TKL"),
    &kpic!("logitech-g-pro-x-tkl-rapid", "Logitech G PRO X TKL RAPID"),
    &kpic!("logitech-g-pro-x2-rapid", "Logitech G PRO X2 RAPID"),
    &kpic!("logitech-g-pro-x-60", "Logitech G PRO X 60"),
    &kpic!("logitech-g915-lightspeed", "Logitech G915 LIGHTSPEED"),
    &kpic!("logitech-g915-tkl", "Logitech G915 TKL"),
    &kpic!("logitech-g915-x-lightspeed", "Logitech G915 X LIGHTSPEED"),
    &kpic!("logitech-g915-x-lightspeed-tkl", "Logitech G915 X LIGHTSPEED TKL"),
    &kpic!("logitech-g815", "Logitech G815"),
    &kpic!("logitech-g413-tkl-se", "Logitech G413 TKL SE"),
    &kpic!("logitech-g715", "Logitech G715"),
    &kpic!("steelseries-apex-pro", "SteelSeries Apex Pro"),
    &kpic!("steelseries-apex-pro-tkl", "SteelSeries Apex Pro TKL"),
    &kpic!("steelseries-apex-pro-mini", "SteelSeries Apex Pro Mini · White × Gold"),
    &kpic!("steelseries-apex-pro-tkl-wireless-2023", "SteelSeries Apex Pro TKL Wireless 2023"),
    &kpic!("steelseries-apex-pro-gen-3", "SteelSeries Apex Pro Gen 3"),
    &kpic!("steelseries-apex-pro-tkl-gen-3", "SteelSeries Apex Pro TKL Gen 3"),
    &kpic!("steelseries-apex-pro-tkl-wireless-gen-3", "SteelSeries Apex Pro TKL Wireless Gen 3"),
    &kpic!("steelseries-apex-7-tkl", "SteelSeries Apex 7 TKL"),
    &kpic!("steelseries-apex-9-mini", "SteelSeries Apex 9 Mini"),
    &kpic!("steelseries-apex-9-tkl", "SteelSeries Apex 9 TKL"),
    &kpic!("hyperx-alloy-origins", "HyperX Alloy Origins"),
    &kpic!("hyperx-alloy-origins-core", "HyperX Alloy Origins Core"),
    &kpic!("hyperx-alloy-origins-60", "HyperX Alloy Origins 60"),
    &kpic!("hyperx-alloy-origins-65", "HyperX Alloy Origins 65"),
    &kpic!("hyperx-alloy-fps-pro", "HyperX Alloy FPS Pro"),
    &kpic!("hyperx-alloy-rise-75", "HyperX Alloy Rise 75"),
    &kpic!("hyperx-alloy-rise", "HyperX Alloy Rise"),
    &kpic!("corsair-k65-rgb-mini", "Corsair K65 RGB MINI"),
    &kpic!("corsair-k65-pro-mini", "Corsair K65 PRO MINI"),
    &kpic!("corsair-k65-plus-wireless", "Corsair K65 PLUS WIRELESS"),
    &kpic!("corsair-k70-rgb-pro", "Corsair K70 RGB PRO"),
    &kpic!("corsair-k70-rgb-tkl", "Corsair K70 RGB TKL"),
    &kpic!("corsair-k70-core", "Corsair K70 CORE"),
    &kpic!("corsair-k70-max", "Corsair K70 MAX"),
    &kpic!("corsair-k100-rgb", "Corsair K100 RGB"),
    &kpic!("corsair-k70-pro-tkl", "Corsair K70 PRO TKL"),
    &kpic!("asus-rog-falchion-ace-75-he", "ASUS ROG Falchion Ace 75 HE"),
    &kpic!("asus-rog-falchion-ace", "ASUS ROG Falchion Ace"),
    &kpic!("asus-rog-falchion-ace-hfx", "ASUS ROG Falchion Ace HFX"),
    &kpic!("asus-rog-falchion-rx-low-profile", "ASUS ROG Falchion RX Low Profile"),
    &kpic!("asus-rog-azoth", "ASUS ROG Azoth"),
    &kpic!("asus-rog-azoth-extreme", "ASUS ROG Azoth Extreme"),
    &kpic!("asus-rog-strix-scope-ii-96-wireless", "ASUS ROG Strix Scope II 96 Wireless"),
    &kpic!("asus-rog-strix-scope-ii", "ASUS ROG Strix Scope II"),
    &kpic!("asus-rog-strix-scope-rx", "ASUS ROG Strix Scope RX"),
    &kpic!("keychron-q1-he", "Keychron Q1 HE"),
    &kpic!("keychron-q1-max", "Keychron Q1 Max"),
    &kpic!("keychron-q2-max", "Keychron Q2 Max"),
    &kpic!("keychron-q3-max", "Keychron Q3 Max"),
    &kpic!("keychron-q5-max", "Keychron Q5 Max"),
    &kpic!("keychron-q6-max", "Keychron Q6 Max"),
    &kpic!("keychron-k2-he", "Keychron K2 HE"),
    &kpic!("keychron-k2-pro", "Keychron K2 Pro"),
    &kpic!("keychron-k6", "Keychron K6"),
    &kpic!("keychron-k8-pro", "Keychron K8 Pro"),
    &kpic!("keychron-v1-max", "Keychron V1 Max"),
    &kpic!("ducky-one-2-mini", "Ducky One 2 Mini"),
    &kpic!("ducky-one-2-sf", "Ducky One 2 SF"),
    &kpic!("ducky-one-3-mini", "Ducky One 3 Mini"),
    &kpic!("ducky-one-3-tkl", "Ducky One 3 TKL"),
    &kpic!("ducky-one-3", "Ducky One 3"),
    &kpic!("drunkdeer-a75", "DrunkDeer A75"),
    &kpic!("drunkdeer-g65", "DrunkDeer G65"),
    &kpic!("endgame-gear-kb65he", "Endgame Gear KB65HE"),
    &kpic!("pulsar-pcmk-2-he-tkl", "Pulsar PCMK 2 HE TKL"),
    &kpic!("nuphy-air75-v2", "NuPhy Air75 V2"),
    &kpic!("nuphy-air60-v2", "NuPhy Air60 V2"),
    &kpic!("melgeek-made68", "MelGeek MADE68"),
    &kpic!("aula-f75", "AULA F75"),
    &kpic!("wobkey-rainy75", "WOBKEY Rainy75"),
    &kpic!("monsgeek-m1w", "MonsGeek M1W"),
    &kpic!("akko-5075b-plus", "Akko 5075B Plus"),
    &kpic!("glorious-gmmk-pro", "Glorious GMMK PRO"),
    &kpic!("wooting-60he-v2-split", "Wooting 60HE v2 · Split"),
    &kpic!("wooting-80he-plus-abs", "Wooting 80HE+ · ABS"),
    &kpic!("wooting-80he-plus-module-split", "Wooting 80HE+ Module · Split"),
    &kpic!("wooting-60he-plus-optimum", "Wooting 60HE+ · Optimum"),
    &kpic!("wooting-uwu-stealth", "Wooting UwU · Stealth"),
    &kpic!("wooting-80he-ghost", "Wooting 80HE · Ghost"),
    &kpic!("wooting-60he-v2-aluminium", "Wooting 60HE v2 · Aluminium"),
    &kpic!("wooting-60he-plus-module", "Wooting 60HE+ Module"),
    &kpic!("wooting-80he-plus-module-split-knob", "Wooting 80HE+ Module · Split & knob"),
    &kpic!("wooting-60he-plus-alumaze60", "Wooting 60HE+ · Alumaze60"),
    &kpic!("wooting-80he-module", "Wooting 80HE Module"),
    &kpic!("wooting-60he-v2-module", "Wooting 60HE v2 Module"),
    &kpic!("wooting-80he-plus-module", "Wooting 80HE+ Module"),
    &kpic!("wooting-uwu-full-motion", "Wooting UwU · Full Motion"),
    &kpic!("wooting-one-uk", "Wooting One (UK)"),
    &kpic!("wooting-two-uk", "Wooting Two (UK)"),
    &kpic!("wooting-two-lekker-uk", "Wooting Two Lekker Edition (UK)"),
    &kpic!("wooting-two-he-uk", "Wooting Two HE (UK)"),
    &kpic!("wooting-60he-uk", "Wooting 60HE (UK)"),
    &kpic!("wooting-60he-plus-uk", "Wooting 60HE+ (UK)"),
    &kpic!("wooting-60he-v2-uk", "Wooting 60HE v2 (UK)"),
    &kpic!("wooting-80he-uk", "Wooting 80HE (UK)"),
    &kpic!("wooting-80he-plus-uk", "Wooting 80HE+ (UK)"),
    &kpic!("wooting-80he-tenz-takeover-uk", "Wooting 80HE TenZ Takeover (UK)"),
    &kpic!("wooting-60he-v2-split-uk", "Wooting 60HE v2 · Split (UK)"),
    &kpic!("wooting-80he-plus-abs-uk", "Wooting 80HE+ · ABS (UK)"),
    &kpic!("wooting-80he-plus-module-split-uk", "Wooting 80HE+ Module · Split (UK)"),
    &kpic!("wooting-60he-plus-optimum-uk", "Wooting 60HE+ · Optimum (UK)"),
    &kpic!("wooting-80he-ghost-uk", "Wooting 80HE · Ghost (UK)"),
    &kpic!("wooting-60he-v2-aluminium-uk", "Wooting 60HE v2 · Aluminium (UK)"),
    &kpic!("wooting-60he-plus-module-uk", "Wooting 60HE+ Module (UK)"),
    &kpic!("wooting-80he-plus-module-split-knob-uk", "Wooting 80HE+ Module · Split & knob (UK)"),
    &kpic!("wooting-60he-plus-alumaze60-uk", "Wooting 60HE+ · Alumaze60 (UK)"),
    &kpic!("wooting-80he-module-uk", "Wooting 80HE Module (UK)"),
    &kpic!("wooting-60he-v2-module-uk", "Wooting 60HE v2 Module (UK)"),
    &kpic!("wooting-80he-plus-module-uk", "Wooting 80HE+ Module (UK)"),
    &kpic!("logitech-g713", "Logitech G713"),
    &kpic!("logitech-g515", "Logitech G515"),
    &kpic!("logitech-g513", "Logitech G513"),
    &kpic!("logitech-g413", "Logitech G413 · Silver"),
    &kpic!("logitech-g213", "Logitech G213"),
    &kpic!("logitech-mx-mechanical-mini", "Logitech MX Mechanical Mini"),
    &kpic!("logitech-mx-mechanical", "Logitech MX Mechanical"),
    &kpic!("logitech-mx-keys-mini", "Logitech MX Keys Mini"),
    &kpic!("logitech-mx-keys", "Logitech MX Keys"),
    &kpic!("razer-huntsman", "Razer Huntsman"),
    &kpic!("razer-blackwidow-v4", "Razer BlackWidow V4"),
    &kpic!("razer-blackwidow-v3", "Razer BlackWidow V3"),
    &kpic!("razer-blackwidow", "Razer BlackWidow"),
    &kpic!("razer-ornata-v3", "Razer Ornata V3"),
    &kpic!("razer-ornata", "Razer Ornata"),
    &kpic!("razer-cynosa", "Razer Cynosa"),
    &kpic!("corsair-k55", "Corsair K55"),
    &kpic!("steelseries-apex-7", "SteelSeries Apex 7"),
    &kpic!("steelseries-apex-3", "SteelSeries Apex 3"),
    &kpic!("keychron-q1", "Keychron Q1"),
    &kpic!("keychron-k2", "Keychron K2"),
    &kpic!("corsair-k65", "Corsair K65"),
    &kpic!("corsair-k70", "Corsair K70"),
    &kpic!("razer-deathstalker-v2", "Razer DeathStalker V2"),
    &kpic!("redragon-bk7114", "Redragon Slim BK7114"),
    &kpic!("redragon-k501", "Redragon Asura K501"),
    &kpic!("redragon-k502", "Redragon Karura K502"),
    &kpic!("redragon-k503", "Redragon Harpe K503"),
    &kpic!("redragon-k505", "Redragon Yaksa K505"),
    &kpic!("redragon-k506", "Redragon Centaur K506"),
    &kpic!("redragon-k507", "Redragon Ahas K507"),
    &kpic!("redragon-k509", "Redragon Dyaus K509"),
    &kpic!("redragon-k511", "Redragon K511"),
    &kpic!("redragon-k512", "Redragon Shiva K512"),
    &kpic!("redragon-k513", "Redragon Aditya K513"),
    &kpic!("redragon-k514", "Redragon Nagato K514"),
    &kpic!("redragon-k515", "Redragon Shiva K515"),
    &kpic!("redragon-k516", "Redragon Shiva K516"),
    &kpic!("redragon-k517", "Redragon Varro K517"),
    &kpic!("redragon-k518", "Redragon Crux K518"),
    &kpic!("redragon-k519", "Redragon Crescent K519"),
    &kpic!("redragon-k521", "Redragon K521"),
    &kpic!("redragon-k522", "Redragon Shiva K522"),
    &kpic!("redragon-k524", "Redragon Crescent K524"),
    &kpic!("redragon-k525", "Redragon Shiva Lite K525"),
    &kpic!("redragon-k526", "Redragon Volcano K526"),
    &kpic!("redragon-k528", "Redragon Vex K528"),
    &kpic!("redragon-k530", "Redragon Draconic K530"),
    &kpic!("redragon-k535", "Redragon Apas K535"),
    &kpic!("redragon-k539", "Redragon Anubis K539"),
    &kpic!("redragon-k550", "Redragon Yama K550"),
    &kpic!("redragon-k551", "Redragon Mitra K551"),
    &kpic!("redragon-k552", "Redragon Kumara K552"),
    &kpic!("redragon-k553", "Redragon Usas K553"),
    &kpic!("redragon-k555", "Redragon Indrah K555"),
    &kpic!("redragon-k556", "Redragon Devarajas K556"),
    &kpic!("redragon-k557", "Redragon Kala K557"),
    &kpic!("redragon-k558", "Redragon Anala K558"),
    &kpic!("redragon-k559", "Redragon Varuna K559"),
    &kpic!("redragon-k560", "Redragon Hara K560"),
    &kpic!("redragon-k561", "Redragon Visnu K561"),
    &kpic!("redragon-k563", "Redragon Surya K563"),
    &kpic!("redragon-k565", "Redragon Rudra K565"),
    &kpic!("redragon-k567", "Redragon K567"),
    &kpic!("redragon-k568", "Redragon Dark Avenger K568"),
    &kpic!("redragon-k569", "Redragon Aryaman K569"),
    &kpic!("redragon-k570", "Redragon Pratyusa K570"),
    &kpic!("redragon-k571", "Redragon Siva K571"),
    &kpic!("redragon-k572", "Redragon Apa K572"),
    &kpic!("redragon-k576", "Redragon Daksa K576"),
    &kpic!("redragon-k577", "Redragon Kali K577"),
    &kpic!("redragon-k578", "Redragon Kama K578"),
    &kpic!("redragon-k579", "Redragon Manyu K579"),
    &kpic!("redragon-k580", "Redragon Vata K580"),
    &kpic!("redragon-k581", "Redragon Sani K581"),
    &kpic!("redragon-k582", "Redragon Surara K582"),
    &kpic!("redragon-k583", "Redragon Ida K583"),
    &kpic!("redragon-k585", "Redragon Diti K585"),
    &kpic!("redragon-k586", "Redragon Brahma K586"),
    &kpic!("redragon-k587", "Redragon Magic Wand K587"),
    &kpic!("redragon-k588", "Redragon Broadsword K588"),
    &kpic!("redragon-k589", "Redragon Shrapnel K589"),
    &kpic!("redragon-k590", "Redragon Mahoraga K590"),
    &kpic!("redragon-k591", "Redragon Parvati K591"),
    &kpic!("redragon-k592", "Redragon K592"),
    &kpic!("redragon-k595", "Redragon Ratri K595"),
    &kpic!("redragon-k596", "Redragon Vishnu K596"),
    &kpic!("redragon-k598", "Redragon Knight K598"),
    &kpic!("redragon-k599", "Redragon Deimos K599"),
    &kpic!("redragon-k601", "Redragon Ditix K601"),
    &kpic!("redragon-k603", "Redragon K603"),
    &kpic!("redragon-k605", "Redragon Alien K605"),
    &kpic!("redragon-k606", "Redragon Lakshmi K606"),
    &kpic!("redragon-k607", "Redragon K607"),
    &kpic!("redragon-k608", "Redragon Valheim K608"),
    &kpic!("redragon-k609", "Redragon Horus SE K609"),
    &kpic!("redragon-k611", "Redragon Bes K611"),
    &kpic!("redragon-k613", "Redragon Jax K613"),
    &kpic!("redragon-k614", "Redragon Anivia K614"),
    &kpic!("redragon-k615", "Redragon K615"),
    &kpic!("redragon-k616", "Redragon Fizz Pro K616"),
    &kpic!("redragon-k617", "Redragon Fizz K617"),
    &kpic!("redragon-k618", "Redragon Horus K618"),
    &kpic!("redragon-k619", "Redragon Horus K619"),
    &kpic!("redragon-k621", "Redragon Horus K621"),
    &kpic!("redragon-k622", "Redragon Horus K622"),
    &kpic!("redragon-k623", "Redragon Hades K623"),
    &kpic!("redragon-k624", "Redragon Elise K624"),
    &kpic!("redragon-k625", "Redragon K625"),
    &kpic!("redragon-k626", "Redragon Ashe K626"),
    &kpic!("redragon-k627", "Redragon Zed K627"),
    &kpic!("redragon-k628", "Redragon Pollux K628"),
    &kpic!("redragon-k629", "Redragon K629"),
    &kpic!("redragon-k630", "Redragon Dragonborn K630"),
    &kpic!("redragon-k631", "Redragon Castor K631"),
    &kpic!("redragon-k632", "Redragon Noctis K632"),
    &kpic!("redragon-k633", "Redragon K633"),
    &kpic!("redragon-k634", "Redragon Traric K634"),
    &kpic!("redragon-k635", "Redragon K635"),
    &kpic!("redragon-k636", "Redragon K636"),
    &kpic!("redragon-k637", "Redragon Galio K637"),
    &kpic!("redragon-k641", "Redragon Shaco K641"),
    &kpic!("redragon-k642", "Redragon Akali K642"),
    &kpic!("redragon-k643", "Redragon Veigar K643"),
    &kpic!("redragon-k644", "Redragon Caraxes K644"),
    &kpic!("redragon-k645", "Redragon Cass K645"),
    &kpic!("redragon-k647", "Redragon Soraka K647"),
    &kpic!("redragon-k648", "Redragon Olaf K648"),
    &kpic!("redragon-k649", "Redragon Elf K649"),
    &kpic!("redragon-k652", "Redragon Azure K652"),
    &kpic!("redragon-k653", "Redragon Sion K653"),
    &kpic!("redragon-k654", "Redragon Bluesiren K654"),
    &kpic!("redragon-k655", "Redragon Magic Wand SE K655"),
    &kpic!("redragon-k656", "Redragon Garen K656"),
    &kpic!("redragon-k658", "Redragon Irelia K658"),
    &kpic!("redragon-k660", "Redragon K660"),
    &kpic!("redragon-k661", "Redragon K661"),
    &kpic!("redragon-k662", "Redragon Gwern K662"),
    &kpic!("redragon-k664", "Redragon Gloria K664"),
    &kpic!("redragon-k668", "Redragon Trundle K668"),
    &kpic!("redragon-k669", "Redragon Ziggs K669"),
    &kpic!("redragon-k670", "Redragon Argo K670"),
    &kpic!("redragon-k671", "Redragon K671"),
    &kpic!("redragon-k673", "Redragon Ucal K673"),
    &kpic!("redragon-k675", "Redragon Vili K675"),
    &kpic!("redragon-k677", "Redragon Rammus K677"),
    &kpic!("redragon-k678", "Redragon Singed K678"),
    &kpic!("redragon-k679", "Redragon K679"),
    &kpic!("redragon-k681", "Redragon Cyrus K681"),
    &kpic!("redragon-k683", "Redragon Fidd K683"),
    &kpic!("redragon-k684", "Redragon K684"),
    &kpic!("redragon-k685", "Redragon Faye K685"),
    &kpic!("redragon-k686", "Redragon Eisa K686"),
    &kpic!("redragon-k687", "Redragon Penumbra K687"),
    &kpic!("redragon-k688", "Redragon K688"),
    &kpic!("redragon-k689", "Redragon Wyvern K689"),
    &kpic!("redragon-k699", "Redragon Ziggs K699"),
    &kpic!("redragon-k700", "Redragon K700"),
    &kpic!("redragon-k701", "Redragon Irelia K701"),
    &kpic!("redragon-k705", "Redragon K705"),
    &kpic!("redragon-k706", "Redragon Aether K706"),
    &kpic!("redragon-k707", "Redragon Star Blade K707"),
    &kpic!("redragon-k708", "Redragon K708"),
    &kpic!("redragon-k709", "Redragon Nova K709"),
    &kpic!("redragon-k710", "Redragon K710"),
    &kpic!("redragon-k713", "Redragon K713"),
    &kpic!("redragon-k714", "Redragon Landshaker K714"),
    &kpic!("redragon-k715", "Redragon Finke K715"),
    &kpic!("redragon-k716", "Redragon Cyclone K716"),
    &kpic!("redragon-k717", "Redragon Alcor K717"),
    &kpic!("redragon-k718", "Redragon Caesura K718"),
    &kpic!("redragon-k719", "Redragon Galatin K719"),
    &kpic!("redragon-k720", "Redragon Eclipse K720"),
    &kpic!("redragon-k721", "Redragon Stormhunter K721"),
    &kpic!("redragon-k722", "Redragon Ironguard K722"),
    &kpic!("redragon-k723", "Redragon K723"),
    &kpic!("redragon-k724", "Redragon Behemoth K724"),
    &kpic!("redragon-k725", "Redragon Glintstone K725"),
    &kpic!("redragon-k726", "Redragon Eisa LCD XL K726"),
    &kpic!("redragon-k727", "Redragon Uranus K727"),
    &kpic!("redragon-k728", "Redragon Antonium K728"),
    &kpic!("redragon-k729", "Redragon Otiim K729"),
    &kpic!("redragon-k730", "Redragon Draconic V2 K730"),
    &kpic!("redragon-k732", "Redragon K732"),
    &kpic!("redragon-k733", "Redragon Cove K733"),
    &kpic!("redragon-k734", "Redragon K734"),
    &kpic!("redragon-k735", "Redragon Ghostblade K735"),
    &kpic!("redragon-k736", "Redragon Nephrite K736"),
    &kpic!("redragon-k737", "Redragon Uranus K737"),
    &kpic!("redragon-k738", "Redragon K738"),
    &kpic!("redragon-k739", "Redragon Uranus K739"),
    &kpic!("redragon-k740", "Redragon Dharma K740"),
    &kpic!("redragon-k742", "Redragon K742"),
    &kpic!("redragon-k743", "Redragon Antonium K743"),
    &kpic!("redragon-k744", "Redragon Faye K744"),
    &kpic!("redragon-k745", "Redragon Antonium K745"),
    &kpic!("redragon-k746", "Redragon Wildslash K746"),
    &kpic!("redragon-k753", "Redragon Venom K753"),
    &kpic!("redragon-k754", "Redragon Popvu87 K754"),
    &kpic!("redragon-k756", "Redragon K756"),
    &kpic!("redragon-k758", "Redragon Abyssal K758"),
    &kpic!("redragon-k761", "Redragon Wyvern K761"),
    &kpic!("redragon-k762", "Redragon Terraflare K762"),
    &kpic!("redragon-k768", "Redragon Eisa K768"),
    &kpic!("redragon-k769", "Redragon Nubula K769"),
    &kpic!("redragon-k771", "Redragon K771"),
    &kpic!("redragon-k774", "Redragon Apex-Hive K774"),
    &kpic!("redragon-k776", "Redragon Grind K776"),
    &kpic!("redragon-k784", "Redragon Valo K784"),
    &kpic!("corsair-k57-rgb-wireless", "Corsair K57 RGB Wireless"),
    &kpic!("corsair-makr-75", "Corsair Makr 75"),
    &kpic!("razer-joro", "Razer Joro"),
    &kpic!("corsair-k100-air-wireless", "Corsair K100 Air Wireless"),
    &kpic!("corsair-k70-core-tkl-wireless", "Corsair K70 Core TKL Wireless"),
    &kpic!("corsair-k70-pro-mini-wireless", "Corsair K70 Pro Mini Wireless"),
    &kpic!("razer-blackwidow-v3-pro", "Razer BlackWidow V3 Pro"),
    &kpic!("razer-blackwidow-v4-mini-hyperspeed", "Razer BlackWidow V4 Mini HyperSpeed"),
    &kpic!("razer-blackwidow-v4-tenkeyless-hyperspeed", "Razer BlackWidow V4 Tenkeyless HyperSpeed"),
];

/// A built-in picture by its slug.
pub fn pic(slug: &str) -> Option<&'static Pic> {
    PICS.iter().copied().find(|p| p.slug == slug)
}

/// Whether Windows is set to a UK keyboard, which has a taller Enter and one more key.
fn uk_layout() -> bool {
    static UK: OnceLock<bool> = OnceLock::new();
    *UK.get_or_init(|| unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout(0) } as usize & 0xFFFF == 0x0809)
}

/// A model's picture: its UK version where there is one and Windows is set to a UK keyboard.
fn pic_for(slug: &str, uk: bool) -> Option<&'static Pic> {
    uk.then(|| pic(&format!("{slug}-uk"))).flatten().or_else(|| pic(slug))
}

/// A keyboard's pictures decoded and ready to draw.
pub struct Art {
    pub slug: String,
    pub real: image::RgbaImage,
    pub basic: image::RgbaImage,
    pub plan: Plan,
    caps_real: CapStyle,
    caps_basic: CapStyle,
}

impl Art {
    pub fn decode(slug: &str, real: &[u8], basic: &[u8], keys: &str) -> Result<Art, String> {
        let plan = Plan::parse(keys)?;
        let real = image::load_from_memory(real).map_err(|e| format!("realistic picture: {e}"))?.to_rgba8();
        let basic = image::load_from_memory(basic).map_err(|e| format!("basic picture: {e}"))?.to_rgba8();
        // One plan places the keys in both, so both must be the same shape.
        let ratio = |i: &image::RgbaImage| i.width() as f32 / i.height().max(1) as f32;
        if (ratio(&real) / ratio(&basic) - 1.0).abs() > 0.02 {
            return Err("the realistic and basic pictures are different shapes".into());
        }
        let caps_real = plan.caps.unwrap_or_else(|| CapStyle::sample(&real, &plan.keys));
        let caps_basic = plan.caps_basic.unwrap_or_else(|| CapStyle::sample(&basic, &plan.keys));
        Ok(Art { slug: slug.to_string(), real, basic, plan, caps_real, caps_basic })
    }

    /// The picture for a look. Standard has none: Padloom draws that itself.
    pub fn image(&self, look: KeyboardLook) -> Option<&image::RgbaImage> {
        match look {
            KeyboardLook::Standard => None,
            KeyboardLook::Basic => Some(&self.basic),
            KeyboardLook::Realistic => Some(&self.real),
        }
    }

    pub fn caps(&self, look: KeyboardLook) -> CapStyle {
        match look {
            KeyboardLook::Standard => CapStyle::PLAIN,
            KeyboardLook::Basic => self.caps_basic,
            KeyboardLook::Realistic => self.caps_real,
        }
    }
}

pub struct Model {
    pub name: &'static str,
    /// Its maker's USB vendor IDs. None means any maker: the name alone decides.
    vendors: &'static [u16],
    /// Ways the keyboard's own name gives it away: each is a few lower-case words, and a name
    /// with all of them, in any order, is this keyboard.
    names: &'static [&'static str],
    /// The slug of its picture.
    pub pic: &'static str,
}

const ANY: &[u16] = &[];

const fn kb(name: &'static str, vendors: &'static [u16], names: &'static [&'static str], pic: &'static str) -> Model {
    Model { name, vendors, names, pic }
}

/// Names with the most words first, so a TKL or Mini is never taken for the full-size keyboard of
/// the same family: the first model that matches wins.
pub static MODELS: &[Model] = &[
    // Wireless boards the battery reading names, each with a picture of its own.
    kb("Razer BlackWidow V4 Tenkeyless HyperSpeed", &[RAZER], &["blackwidow v4 tenkeyless", "blackwidow v4 tkl"], "razer-blackwidow-v4-tenkeyless-hyperspeed"),
    kb("Razer BlackWidow V4 Mini HyperSpeed", &[RAZER], &["blackwidow v4 mini"], "razer-blackwidow-v4-mini-hyperspeed"),
    kb("Razer BlackWidow V3 Pro", &[RAZER], &["blackwidow v3 pro"], "razer-blackwidow-v3-pro"),
    kb("Razer Joro", &[RAZER], &["joro"], "razer-joro"),
    kb("Corsair K70 Core TKL Wireless", &[CORSAIR], &["k70 core tkl", "k70 core tenkeyless"], "corsair-k70-core-tkl-wireless"),
    kb("Corsair K70 Pro Mini Wireless", &[CORSAIR], &["k70 pro mini"], "corsair-k70-pro-mini-wireless"),
    kb("Corsair K100 Air Wireless", &[CORSAIR], &["k100 air"], "corsair-k100-air-wireless"),
    kb("Corsair K57 RGB Wireless", &[CORSAIR], &["k57"], "corsair-k57-rgb-wireless"),
    kb("Corsair Makr 75", &[CORSAIR], &["makr 75"], "corsair-makr-75"),
    kb("SteelSeries Apex Pro TKL Wireless Gen 3", &[STEELSERIES], &["apex pro tkl wireless gen 3", "apex pro tenkeyless wireless gen 3"], "steelseries-apex-pro-tkl-wireless-gen-3"),
    kb("SteelSeries Apex Pro TKL Gen 3", &[STEELSERIES], &["apex pro tkl gen 3", "apex pro tenkeyless gen 3"], "steelseries-apex-pro-tkl-gen-3"),
    kb("Razer Huntsman V3 Pro TKL", &[RAZER], &["huntsman v3 pro tkl", "huntsman v3 pro tenkeyless"], "razer-huntsman-v3-pro-tkl"),
    kb("Razer Huntsman V3 Pro Mini", &[RAZER], &["huntsman v3 pro mini"], "razer-huntsman-v3-pro-mini"),
    kb("Razer DeathStalker V2 Pro TKL", &[RAZER], &["deathstalker v2 pro tkl", "deathstalker v2 pro tenkeyless"], "razer-deathstalker-v2-pro-tkl"),
    kb("Logitech G PRO X TKL RAPID", &[LOGITECH], &["pro x tkl rapid", "pro x tenkeyless rapid"], "logitech-g-pro-x-tkl-rapid"),
    kb("SteelSeries Apex Pro TKL Wireless 2023", &[STEELSERIES], &["apex pro tkl wireless"], "steelseries-apex-pro-tkl-wireless-2023"),
    kb("SteelSeries Apex Pro Gen 3", &[STEELSERIES], &["apex pro gen 3"], "steelseries-apex-pro-gen-3"),
    kb("ASUS ROG Falchion Ace 75 HE", &[ASUS], &["falchion ace 75 he"], "asus-rog-falchion-ace-75-he"),
    kb("ASUS ROG Strix Scope II 96 Wireless", &[ASUS], &["strix scope ii 96"], "asus-rog-strix-scope-ii-96-wireless"),
    kb("Ducky One 2 Mini", ANY, &["ducky one 2 mini", "ducky one2 mini"], "ducky-one-2-mini"),
    kb("Ducky One 2 SF", ANY, &["ducky one 2 sf", "ducky one2 sf"], "ducky-one-2-sf"),
    kb("Ducky One 3 Mini", ANY, &["ducky one 3 mini", "ducky one3 mini"], "ducky-one-3-mini"),
    kb("Ducky One 3 TKL", ANY, &["ducky one 3 tkl", "ducky one3 tkl"], "ducky-one-3-tkl"),
    kb("Razer Huntsman V3 Pro", &[RAZER], &["huntsman v3 pro"], "razer-huntsman-v3-pro"),
    kb("Razer Huntsman Tournament Edition", &[RAZER], &["huntsman tournament edition", "huntsman te"], "razer-huntsman-tournament-edition"),
    kb("Razer Huntsman V2 TKL", &[RAZER], &["huntsman v2 tkl", "huntsman v2 tenkeyless"], "razer-huntsman-v2-tkl"),
    kb("Razer BlackWidow V4 Pro", &[RAZER], &["blackwidow v4 pro"], "razer-blackwidow-v4-pro"),
    kb("Razer BlackWidow V4 75%", &[RAZER], &["blackwidow v4 75"], "razer-blackwidow-v4-75"),
    kb("Razer BlackWidow V3 TKL", &[RAZER], &["blackwidow v3 tkl", "blackwidow v3 tenkeyless"], "razer-blackwidow-v3-tkl"),
    kb("Razer BlackWidow V3 Mini HyperSpeed", &[RAZER], &["blackwidow v3 mini"], "razer-blackwidow-v3-mini-hyperspeed"),
    kb("Razer DeathStalker V2 Pro", &[RAZER], &["deathstalker v2 pro"], "razer-deathstalker-v2-pro"),
    kb("Logitech G PRO X TKL", &[LOGITECH], &["pro x tkl", "pro x tenkeyless"], "logitech-g-pro-x-tkl"),
    kb("Logitech G PRO X2 RAPID", &[LOGITECH], &["pro x2 rapid"], "logitech-g-pro-x2-rapid"),
    kb("Logitech G PRO X 60", &[LOGITECH], &["pro x 60"], "logitech-g-pro-x-60"),
    kb("Logitech G915 X LIGHTSPEED TKL", &[LOGITECH], &["g915 x tkl", "g915 x tenkeyless"], "logitech-g915-x-lightspeed-tkl"),
    kb("Logitech G413 TKL SE", &[LOGITECH], &["g413 tkl se", "g413 tenkeyless se"], "logitech-g413-tkl-se"),
    kb("SteelSeries Apex Pro TKL", &[STEELSERIES], &["apex pro tkl", "apex pro tenkeyless"], "steelseries-apex-pro-tkl"),
    kb("SteelSeries Apex Pro Mini", &[STEELSERIES], &["apex pro mini"], "steelseries-apex-pro-mini"),
    kb("SteelSeries Apex 7 TKL", &[STEELSERIES], &["apex 7 tkl", "apex 7 tenkeyless"], "steelseries-apex-7-tkl"),
    kb("SteelSeries Apex 9 Mini", &[STEELSERIES], &["apex 9 mini"], "steelseries-apex-9-mini"),
    kb("SteelSeries Apex 9 TKL", &[STEELSERIES], &["apex 9 tkl", "apex 9 tenkeyless"], "steelseries-apex-9-tkl"),
    kb("HyperX Alloy Origins Core", ANY, &["alloy origins core"], "hyperx-alloy-origins-core"),
    kb("HyperX Alloy Origins 60", ANY, &["alloy origins 60"], "hyperx-alloy-origins-60"),
    kb("HyperX Alloy Origins 65", ANY, &["alloy origins 65"], "hyperx-alloy-origins-65"),
    kb("HyperX Alloy FPS Pro", ANY, &["alloy fps pro"], "hyperx-alloy-fps-pro"),
    kb("HyperX Alloy Rise 75", ANY, &["alloy rise 75"], "hyperx-alloy-rise-75"),
    kb("Corsair K65 PRO MINI", &[CORSAIR], &["k65 pro mini"], "corsair-k65-pro-mini"),
    kb("Corsair K70 PRO TKL", &[CORSAIR], &["k70 pro tkl", "k70 pro tenkeyless"], "corsair-k70-pro-tkl"),
    kb("ASUS ROG Falchion Ace HFX", &[ASUS], &["falchion ace hfx"], "asus-rog-falchion-ace-hfx"),
    kb("ASUS ROG Strix Scope II", &[ASUS], &["strix scope ii"], "asus-rog-strix-scope-ii"),
    kb("ASUS ROG Strix Scope RX", &[ASUS], &["strix scope rx"], "asus-rog-strix-scope-rx"),
    kb("Ducky One 3", ANY, &["ducky one 3", "ducky one3"], "ducky-one-3"),
    kb("Pulsar PCMK 2 HE TKL", ANY, &["pcmk 2 he", "pcmk2 he"], "pulsar-pcmk-2-he-tkl"),
    kb("Logitech MX Mechanical Mini", &[LOGITECH], &["mx mechanical mini"], "logitech-mx-mechanical-mini"),
    kb("Logitech MX Keys Mini", &[LOGITECH], &["mx keys mini"], "logitech-mx-keys-mini"),
    kb("Wooting Two Lekker Edition", &[WOOTING], &["two lekker"], "wooting-two-lekker"),
    kb("Wooting Two HE", &[WOOTING], &["two he"], "wooting-two-he"),
    kb("Wooting 60HE+", &[WOOTING], &["60he plus"], "wooting-60he-plus"),
    kb("Wooting 60HE v2", &[WOOTING], &["60he v2"], "wooting-60he-v2"),
    kb("Wooting 80HE+", &[WOOTING], &["80he plus"], "wooting-80he-plus"),
    kb("Wooting 80HE TenZ Takeover", &[WOOTING], &["80he tenz"], "wooting-80he-tenz-takeover"),
    kb("Razer Huntsman Mini", &[RAZER], &["huntsman mini"], "razer-huntsman-mini"),
    kb("Razer Huntsman V2", &[RAZER], &["huntsman v2"], "razer-huntsman-v2"),
    kb("Logitech G PRO", &[LOGITECH], &["pro keyboard"], "logitech-g-pro"),
    kb("Logitech G PRO X", &[LOGITECH], &["pro x"], "logitech-g-pro-x"),
    kb("Logitech G915 TKL", &[LOGITECH], &["g915 tkl", "g913 tkl"], "logitech-g915-tkl"),
    kb("Logitech G915 X LIGHTSPEED", &[LOGITECH], &["g915 x"], "logitech-g915-x-lightspeed"),
    kb("SteelSeries Apex Pro", &[STEELSERIES], &["apex pro"], "steelseries-apex-pro"),
    kb("HyperX Alloy Origins", ANY, &["alloy origins"], "hyperx-alloy-origins"),
    kb("HyperX Alloy Rise", ANY, &["alloy rise"], "hyperx-alloy-rise"),
    kb("Corsair K65 RGB MINI", &[CORSAIR], &["k65 mini"], "corsair-k65-rgb-mini"),
    kb("Corsair K65 PLUS WIRELESS", &[CORSAIR], &["k65 plus"], "corsair-k65-plus-wireless"),
    kb("Corsair K70 RGB PRO", &[CORSAIR], &["k70 pro"], "corsair-k70-rgb-pro"),
    kb("Corsair K70 RGB TKL", &[CORSAIR], &["k70 tkl", "k70 tenkeyless"], "corsair-k70-rgb-tkl"),
    kb("Corsair K70 CORE", &[CORSAIR], &["k70 core"], "corsair-k70-core"),
    kb("Corsair K70 MAX", &[CORSAIR], &["k70 max"], "corsair-k70-max"),
    kb("ASUS ROG Falchion Ace", &[ASUS], &["falchion ace"], "asus-rog-falchion-ace"),
    kb("ASUS ROG Falchion RX Low Profile", &[ASUS], &["falchion rx"], "asus-rog-falchion-rx-low-profile"),
    kb("ASUS ROG Azoth Extreme", &[ASUS], &["azoth extreme"], "asus-rog-azoth-extreme"),
    kb("Keychron Q1 HE", &[KEYCHRON], &["q1 he"], "keychron-q1-he"),
    kb("Keychron Q1 Max", &[KEYCHRON], &["q1 max"], "keychron-q1-max"),
    kb("Keychron Q2 Max", &[KEYCHRON], &["q2 max"], "keychron-q2-max"),
    kb("Keychron Q3 Max", &[KEYCHRON], &["q3 max"], "keychron-q3-max"),
    kb("Keychron Q5 Max", &[KEYCHRON], &["q5 max"], "keychron-q5-max"),
    kb("Keychron Q6 Max", &[KEYCHRON], &["q6 max"], "keychron-q6-max"),
    kb("Keychron K2 HE", &[KEYCHRON], &["k2 he"], "keychron-k2-he"),
    kb("Keychron K2 Pro", &[KEYCHRON], &["k2 pro"], "keychron-k2-pro"),
    kb("Keychron K8 Pro", &[KEYCHRON], &["k8 pro"], "keychron-k8-pro"),
    kb("Keychron V1 Max", &[KEYCHRON], &["v1 max"], "keychron-v1-max"),
    kb("DrunkDeer A75", ANY, &["drunkdeer a75"], "drunkdeer-a75"),
    kb("DrunkDeer G65", ANY, &["drunkdeer g65"], "drunkdeer-g65"),
    kb("NuPhy Air75 V2", ANY, &["air75 v2"], "nuphy-air75-v2"),
    kb("NuPhy Air60 V2", ANY, &["air60 v2"], "nuphy-air60-v2"),
    kb("AULA F75", ANY, &["aula f75"], "aula-f75"),
    kb("WOBKEY Rainy75", ANY, &["rainy75", "rainy 75"], "wobkey-rainy75"),
    kb("Glorious GMMK PRO", ANY, &["gmmk pro"], "glorious-gmmk-pro"),
    kb("Logitech MX Mechanical", &[LOGITECH], &["mx mechanical"], "logitech-mx-mechanical"),
    kb("Logitech MX Keys", &[LOGITECH], &["mx keys"], "logitech-mx-keys"),
    kb("Razer BlackWidow V4", &[RAZER], &["blackwidow v4"], "razer-blackwidow-v4"),
    kb("Razer BlackWidow V3", &[RAZER], &["blackwidow v3"], "razer-blackwidow-v3"),
    kb("Razer Ornata V3", &[RAZER], &["ornata v3"], "razer-ornata-v3"),
    kb("SteelSeries Apex 7", &[STEELSERIES], &["apex 7"], "steelseries-apex-7"),
    kb("SteelSeries Apex 3", &[STEELSERIES], &["apex 3"], "steelseries-apex-3"),
    kb("Razer DeathStalker V2", &[RAZER], &["deathstalker v2"], "razer-deathstalker-v2"),
    kb("Wooting One", &[WOOTING], &["one"], "wooting-one"),
    kb("Wooting Two", &[WOOTING], &["two"], "wooting-two"),
    kb("Wooting 60HE", &[WOOTING], &["60he"], "wooting-60he"),
    kb("Wooting 80HE", &[WOOTING], &["80he"], "wooting-80he"),
    kb("Wooting UwU", &[WOOTING], &["uwu"], "wooting-uwu"),
    kb("Logitech G915 LIGHTSPEED", &[LOGITECH], &["g915", "g913"], "logitech-g915-lightspeed"),
    kb("Logitech G815", &[LOGITECH], &["g815", "g813"], "logitech-g815"),
    kb("Logitech G715", &[LOGITECH], &["g715"], "logitech-g715"),
    kb("Corsair K100 RGB", &[CORSAIR], &["k100"], "corsair-k100-rgb"),
    kb("ASUS ROG Azoth", &[ASUS], &["azoth"], "asus-rog-azoth"),
    kb("Keychron K6", &[KEYCHRON], &["k6"], "keychron-k6"),
    kb("Endgame Gear KB65HE", ANY, &["kb65he"], "endgame-gear-kb65he"),
    kb("MelGeek MADE68", ANY, &["made68"], "melgeek-made68"),
    kb("MonsGeek M1W", ANY, &["m1w"], "monsgeek-m1w"),
    kb("Akko 5075B Plus", ANY, &["5075b"], "akko-5075b-plus"),
    kb("Logitech G713", &[LOGITECH], &["g713"], "logitech-g713"),
    kb("Logitech G515", &[LOGITECH], &["g515"], "logitech-g515"),
    kb("Logitech G513", &[LOGITECH], &["g513", "g512"], "logitech-g513"),
    kb("Logitech G413", &[LOGITECH], &["g413"], "logitech-g413"),
    kb("Logitech G213", &[LOGITECH], &["g213"], "logitech-g213"),
    kb("Razer Huntsman", &[RAZER], &["huntsman"], "razer-huntsman"),
    kb("Razer BlackWidow", &[RAZER], &["blackwidow"], "razer-blackwidow"),
    kb("Razer Ornata", &[RAZER], &["ornata"], "razer-ornata"),
    kb("Razer Cynosa", &[RAZER], &["cynosa"], "razer-cynosa"),
    kb("Corsair K55", &[CORSAIR], &["k55"], "corsair-k55"),
    kb("Keychron Q1", &[KEYCHRON], &["q1"], "keychron-q1"),
    kb("Keychron K2", &[KEYCHRON], &["k2"], "keychron-k2"),
    kb("Corsair K65", &[CORSAIR], &["k65"], "corsair-k65"),
    kb("Corsair K70", &[CORSAIR], &["k70"], "corsair-k70"),
    // Redragon keyboards come from several chip makers, so the maker's ID says nothing: the
    // model number decides, or the model's name next to "Redragon".
    kb("Redragon Magic Wand SE K655", ANY, &["k655", "redragon magic wand se"], "redragon-k655"),
    kb("Redragon Eisa LCD XL K726", ANY, &["k726", "redragon eisa lcd xl"], "redragon-k726"),
    kb("Redragon Shiva Lite K525", ANY, &["k525", "redragon shiva lite"], "redragon-k525"),
    kb("Redragon Dark Avenger K568", ANY, &["k568", "redragon dark avenger"], "redragon-k568"),
    kb("Redragon Magic Wand K587", ANY, &["k587", "redragon magic wand"], "redragon-k587"),
    kb("Redragon Horus SE K609", ANY, &["k609", "redragon horus se"], "redragon-k609"),
    kb("Redragon Fizz Pro K616", ANY, &["k616", "redragon fizz pro"], "redragon-k616"),
    kb("Redragon Star Blade K707", ANY, &["k707", "redragon star blade"], "redragon-k707"),
    kb("Redragon Draconic V2 K730", ANY, &["k730", "redragon draconic v2"], "redragon-k730"),
    kb("Redragon Apex-Hive K774", ANY, &["k774", "redragon apex hive"], "redragon-k774"),
    kb("Redragon Slim BK7114", ANY, &["bk7114", "redragon slim"], "redragon-bk7114"),
    kb("Redragon Asura K501", ANY, &["k501", "redragon asura"], "redragon-k501"),
    kb("Redragon Karura K502", ANY, &["k502", "redragon karura"], "redragon-k502"),
    kb("Redragon Harpe K503", ANY, &["k503", "redragon harpe"], "redragon-k503"),
    kb("Redragon Yaksa K505", ANY, &["k505", "redragon yaksa"], "redragon-k505"),
    kb("Redragon Centaur K506", ANY, &["k506", "redragon centaur"], "redragon-k506"),
    kb("Redragon Ahas K507", ANY, &["k507", "redragon ahas"], "redragon-k507"),
    kb("Redragon Dyaus K509", ANY, &["k509", "redragon dyaus"], "redragon-k509"),
    kb("Redragon Aditya K513", ANY, &["k513", "redragon aditya"], "redragon-k513"),
    kb("Redragon Nagato K514", ANY, &["k514", "redragon nagato"], "redragon-k514"),
    kb("Redragon Varro K517", ANY, &["k517", "redragon varro"], "redragon-k517"),
    kb("Redragon Crux K518", ANY, &["k518", "redragon crux"], "redragon-k518"),
    kb("Redragon Volcano K526", ANY, &["k526", "redragon volcano"], "redragon-k526"),
    kb("Redragon Vex K528", ANY, &["k528", "redragon vex"], "redragon-k528"),
    kb("Redragon Draconic K530", ANY, &["k530", "redragon draconic"], "redragon-k530"),
    kb("Redragon Apas K535", ANY, &["k535", "redragon apas"], "redragon-k535"),
    kb("Redragon Anubis K539", ANY, &["k539", "redragon anubis"], "redragon-k539"),
    kb("Redragon Yama K550", ANY, &["k550", "redragon yama"], "redragon-k550"),
    kb("Redragon Mitra K551", ANY, &["k551", "redragon mitra"], "redragon-k551"),
    kb("Redragon Kumara K552", ANY, &["k552", "redragon kumara"], "redragon-k552"),
    kb("Redragon Usas K553", ANY, &["k553", "redragon usas"], "redragon-k553"),
    kb("Redragon Indrah K555", ANY, &["k555", "redragon indrah"], "redragon-k555"),
    kb("Redragon Devarajas K556", ANY, &["k556", "redragon devarajas"], "redragon-k556"),
    kb("Redragon Kala K557", ANY, &["k557", "redragon kala"], "redragon-k557"),
    kb("Redragon Anala K558", ANY, &["k558", "redragon anala"], "redragon-k558"),
    kb("Redragon Varuna K559", ANY, &["k559", "redragon varuna"], "redragon-k559"),
    kb("Redragon Hara K560", ANY, &["k560", "redragon hara"], "redragon-k560"),
    kb("Redragon Visnu K561", ANY, &["k561", "redragon visnu"], "redragon-k561"),
    kb("Redragon Surya K563", ANY, &["k563", "redragon surya"], "redragon-k563"),
    kb("Redragon Rudra K565", ANY, &["k565", "redragon rudra"], "redragon-k565"),
    kb("Redragon Aryaman K569", ANY, &["k569", "redragon aryaman"], "redragon-k569"),
    kb("Redragon Pratyusa K570", ANY, &["k570", "redragon pratyusa"], "redragon-k570"),
    kb("Redragon Siva K571", ANY, &["k571", "redragon siva"], "redragon-k571"),
    kb("Redragon Apa K572", ANY, &["k572", "redragon apa"], "redragon-k572"),
    kb("Redragon Daksa K576", ANY, &["k576", "redragon daksa"], "redragon-k576"),
    kb("Redragon Kali K577", ANY, &["k577", "redragon kali"], "redragon-k577"),
    kb("Redragon Kama K578", ANY, &["k578", "redragon kama"], "redragon-k578"),
    kb("Redragon Manyu K579", ANY, &["k579", "redragon manyu"], "redragon-k579"),
    kb("Redragon Vata K580", ANY, &["k580", "redragon vata"], "redragon-k580"),
    kb("Redragon Sani K581", ANY, &["k581", "redragon sani"], "redragon-k581"),
    kb("Redragon Surara K582", ANY, &["k582", "redragon surara"], "redragon-k582"),
    kb("Redragon Ida K583", ANY, &["k583", "redragon ida"], "redragon-k583"),
    kb("Redragon Diti K585", ANY, &["k585", "redragon diti"], "redragon-k585"),
    kb("Redragon Brahma K586", ANY, &["k586", "redragon brahma"], "redragon-k586"),
    kb("Redragon Broadsword K588", ANY, &["k588", "redragon broadsword"], "redragon-k588"),
    kb("Redragon Shrapnel K589", ANY, &["k589", "redragon shrapnel"], "redragon-k589"),
    kb("Redragon Mahoraga K590", ANY, &["k590", "redragon mahoraga"], "redragon-k590"),
    kb("Redragon Parvati K591", ANY, &["k591", "redragon parvati"], "redragon-k591"),
    kb("Redragon Ratri K595", ANY, &["k595", "redragon ratri"], "redragon-k595"),
    kb("Redragon Vishnu K596", ANY, &["k596", "redragon vishnu"], "redragon-k596"),
    kb("Redragon Knight K598", ANY, &["k598", "redragon knight"], "redragon-k598"),
    kb("Redragon Deimos K599", ANY, &["k599", "redragon deimos"], "redragon-k599"),
    kb("Redragon Ditix K601", ANY, &["k601", "redragon ditix"], "redragon-k601"),
    kb("Redragon Alien K605", ANY, &["k605", "redragon alien"], "redragon-k605"),
    kb("Redragon Lakshmi K606", ANY, &["k606", "redragon lakshmi"], "redragon-k606"),
    kb("Redragon Valheim K608", ANY, &["k608", "redragon valheim"], "redragon-k608"),
    kb("Redragon Bes K611", ANY, &["k611", "redragon bes"], "redragon-k611"),
    kb("Redragon Jax K613", ANY, &["k613", "redragon jax"], "redragon-k613"),
    kb("Redragon Anivia K614", ANY, &["k614", "redragon anivia"], "redragon-k614"),
    kb("Redragon Fizz K617", ANY, &["k617", "redragon fizz"], "redragon-k617"),
    kb("Redragon Hades K623", ANY, &["k623", "redragon hades"], "redragon-k623"),
    kb("Redragon Elise K624", ANY, &["k624", "redragon elise"], "redragon-k624"),
    kb("Redragon Ashe K626", ANY, &["k626", "redragon ashe"], "redragon-k626"),
    kb("Redragon Zed K627", ANY, &["k627", "redragon zed"], "redragon-k627"),
    kb("Redragon Pollux K628", ANY, &["k628", "redragon pollux"], "redragon-k628"),
    kb("Redragon Dragonborn K630", ANY, &["k630", "redragon dragonborn"], "redragon-k630"),
    kb("Redragon Castor K631", ANY, &["k631", "redragon castor"], "redragon-k631"),
    kb("Redragon Noctis K632", ANY, &["k632", "redragon noctis"], "redragon-k632"),
    kb("Redragon Traric K634", ANY, &["k634", "redragon traric"], "redragon-k634"),
    kb("Redragon Galio K637", ANY, &["k637", "redragon galio"], "redragon-k637"),
    kb("Redragon Shaco K641", ANY, &["k641", "redragon shaco"], "redragon-k641"),
    kb("Redragon Akali K642", ANY, &["k642", "redragon akali"], "redragon-k642"),
    kb("Redragon Veigar K643", ANY, &["k643", "redragon veigar"], "redragon-k643"),
    kb("Redragon Caraxes K644", ANY, &["k644", "redragon caraxes"], "redragon-k644"),
    kb("Redragon Cass K645", ANY, &["k645", "redragon cass"], "redragon-k645"),
    kb("Redragon Soraka K647", ANY, &["k647", "redragon soraka"], "redragon-k647"),
    kb("Redragon Olaf K648", ANY, &["k648", "redragon olaf"], "redragon-k648"),
    kb("Redragon Elf K649", ANY, &["k649", "redragon elf"], "redragon-k649"),
    kb("Redragon Azure K652", ANY, &["k652", "redragon azure"], "redragon-k652"),
    kb("Redragon Sion K653", ANY, &["k653", "redragon sion"], "redragon-k653"),
    kb("Redragon Bluesiren K654", ANY, &["k654", "redragon bluesiren"], "redragon-k654"),
    kb("Redragon Garen K656", ANY, &["k656", "redragon garen"], "redragon-k656"),
    kb("Redragon Gwern K662", ANY, &["k662", "redragon gwern"], "redragon-k662"),
    kb("Redragon Gloria K664", ANY, &["k664", "redragon gloria"], "redragon-k664"),
    kb("Redragon Trundle K668", ANY, &["k668", "redragon trundle"], "redragon-k668"),
    kb("Redragon Argo K670", ANY, &["k670", "redragon argo"], "redragon-k670"),
    kb("Redragon Ucal K673", ANY, &["k673", "redragon ucal"], "redragon-k673"),
    kb("Redragon Vili K675", ANY, &["k675", "redragon vili"], "redragon-k675"),
    kb("Redragon Rammus K677", ANY, &["k677", "redragon rammus"], "redragon-k677"),
    kb("Redragon Singed K678", ANY, &["k678", "redragon singed"], "redragon-k678"),
    kb("Redragon Cyrus K681", ANY, &["k681", "redragon cyrus"], "redragon-k681"),
    kb("Redragon Fidd K683", ANY, &["k683", "redragon fidd"], "redragon-k683"),
    kb("Redragon Penumbra K687", ANY, &["k687", "redragon penumbra"], "redragon-k687"),
    kb("Redragon Aether K706", ANY, &["k706", "redragon aether"], "redragon-k706"),
    kb("Redragon Nova K709", ANY, &["k709", "redragon nova"], "redragon-k709"),
    kb("Redragon Landshaker K714", ANY, &["k714", "redragon landshaker"], "redragon-k714"),
    kb("Redragon Finke K715", ANY, &["k715", "redragon finke"], "redragon-k715"),
    kb("Redragon Cyclone K716", ANY, &["k716", "redragon cyclone"], "redragon-k716"),
    kb("Redragon Alcor K717", ANY, &["k717", "redragon alcor"], "redragon-k717"),
    kb("Redragon Caesura K718", ANY, &["k718", "redragon caesura"], "redragon-k718"),
    kb("Redragon Galatin K719", ANY, &["k719", "redragon galatin"], "redragon-k719"),
    kb("Redragon Eclipse K720", ANY, &["k720", "redragon eclipse"], "redragon-k720"),
    kb("Redragon Stormhunter K721", ANY, &["k721", "redragon stormhunter"], "redragon-k721"),
    kb("Redragon Ironguard K722", ANY, &["k722", "redragon ironguard"], "redragon-k722"),
    kb("Redragon Behemoth K724", ANY, &["k724", "redragon behemoth"], "redragon-k724"),
    kb("Redragon Glintstone K725", ANY, &["k725", "redragon glintstone"], "redragon-k725"),
    kb("Redragon Otiim K729", ANY, &["k729", "redragon otiim"], "redragon-k729"),
    kb("Redragon Cove K733", ANY, &["k733", "redragon cove"], "redragon-k733"),
    kb("Redragon Ghostblade K735", ANY, &["k735", "redragon ghostblade"], "redragon-k735"),
    kb("Redragon Nephrite K736", ANY, &["k736", "redragon nephrite"], "redragon-k736"),
    kb("Redragon Dharma K740", ANY, &["k740", "redragon dharma"], "redragon-k740"),
    kb("Redragon Wildslash K746", ANY, &["k746", "redragon wildslash"], "redragon-k746"),
    kb("Redragon Venom K753", ANY, &["k753", "redragon venom"], "redragon-k753"),
    kb("Redragon Popvu87 K754", ANY, &["k754", "redragon popvu87"], "redragon-k754"),
    kb("Redragon Abyssal K758", ANY, &["k758", "redragon abyssal"], "redragon-k758"),
    kb("Redragon Terraflare K762", ANY, &["k762", "redragon terraflare"], "redragon-k762"),
    kb("Redragon Nubula K769", ANY, &["k769", "redragon nubula"], "redragon-k769"),
    kb("Redragon Grind K776", ANY, &["k776", "redragon grind"], "redragon-k776"),
    kb("Redragon Valo K784", ANY, &["k784", "redragon valo"], "redragon-k784"),
    kb("Redragon K511", ANY, &["k511"], "redragon-k511"),
    kb("Redragon Shiva K512", ANY, &["k512"], "redragon-k512"),
    kb("Redragon Shiva K515", ANY, &["k515"], "redragon-k515"),
    kb("Redragon Shiva K516", ANY, &["k516"], "redragon-k516"),
    kb("Redragon Crescent K519", ANY, &["k519"], "redragon-k519"),
    kb("Redragon K521", ANY, &["k521"], "redragon-k521"),
    kb("Redragon Shiva K522", ANY, &["k522"], "redragon-k522"),
    kb("Redragon Crescent K524", ANY, &["k524"], "redragon-k524"),
    kb("Redragon K567", ANY, &["k567"], "redragon-k567"),
    kb("Redragon K592", ANY, &["k592"], "redragon-k592"),
    kb("Redragon K603", ANY, &["k603"], "redragon-k603"),
    kb("Redragon K607", ANY, &["k607"], "redragon-k607"),
    kb("Redragon K615", ANY, &["k615"], "redragon-k615"),
    kb("Redragon Horus K618", ANY, &["k618"], "redragon-k618"),
    kb("Redragon Horus K619", ANY, &["k619"], "redragon-k619"),
    kb("Redragon Horus K621", ANY, &["k621"], "redragon-k621"),
    kb("Redragon Horus K622", ANY, &["k622"], "redragon-k622"),
    kb("Redragon K625", ANY, &["k625"], "redragon-k625"),
    kb("Redragon K629", ANY, &["k629"], "redragon-k629"),
    kb("Redragon K633", ANY, &["k633"], "redragon-k633"),
    kb("Redragon K635", ANY, &["k635"], "redragon-k635"),
    kb("Redragon K636", ANY, &["k636"], "redragon-k636"),
    kb("Redragon Irelia K658", ANY, &["k658"], "redragon-k658"),
    kb("Redragon K660", ANY, &["k660"], "redragon-k660"),
    kb("Redragon K661", ANY, &["k661"], "redragon-k661"),
    kb("Redragon Ziggs K669", ANY, &["k669"], "redragon-k669"),
    kb("Redragon K671", ANY, &["k671"], "redragon-k671"),
    kb("Redragon K679", ANY, &["k679"], "redragon-k679"),
    kb("Redragon K684", ANY, &["k684"], "redragon-k684"),
    kb("Redragon Faye K685", ANY, &["k685"], "redragon-k685"),
    kb("Redragon Eisa K686", ANY, &["k686"], "redragon-k686"),
    kb("Redragon K688", ANY, &["k688"], "redragon-k688"),
    kb("Redragon Wyvern K689", ANY, &["k689"], "redragon-k689"),
    kb("Redragon Ziggs K699", ANY, &["k699"], "redragon-k699"),
    kb("Redragon K700", ANY, &["k700"], "redragon-k700"),
    kb("Redragon Irelia K701", ANY, &["k701"], "redragon-k701"),
    kb("Redragon K705", ANY, &["k705"], "redragon-k705"),
    kb("Redragon K708", ANY, &["k708"], "redragon-k708"),
    kb("Redragon K710", ANY, &["k710"], "redragon-k710"),
    kb("Redragon K713", ANY, &["k713"], "redragon-k713"),
    kb("Redragon K723", ANY, &["k723"], "redragon-k723"),
    kb("Redragon Uranus K727", ANY, &["k727"], "redragon-k727"),
    kb("Redragon Antonium K728", ANY, &["k728"], "redragon-k728"),
    kb("Redragon K732", ANY, &["k732"], "redragon-k732"),
    kb("Redragon K734", ANY, &["k734"], "redragon-k734"),
    kb("Redragon Uranus K737", ANY, &["k737"], "redragon-k737"),
    kb("Redragon K738", ANY, &["k738"], "redragon-k738"),
    kb("Redragon Uranus K739", ANY, &["k739"], "redragon-k739"),
    kb("Redragon K742", ANY, &["k742"], "redragon-k742"),
    kb("Redragon Antonium K743", ANY, &["k743"], "redragon-k743"),
    kb("Redragon Faye K744", ANY, &["k744"], "redragon-k744"),
    kb("Redragon Antonium K745", ANY, &["k745"], "redragon-k745"),
    kb("Redragon K756", ANY, &["k756"], "redragon-k756"),
    kb("Redragon Wyvern K761", ANY, &["k761"], "redragon-k761"),
    kb("Redragon Eisa K768", ANY, &["k768"], "redragon-k768"),
    kb("Redragon K771", ANY, &["k771"], "redragon-k771"),
    // Known by its name; Padloom's own full-size drawing stands in for a picture of it.
    kb("MageGee GK770", ANY, &["gk770"], "magegee-gk770"),
];

/// Keyboards whose own name says nothing, by maker and product ID, each learnt from a report
/// sent from Padloom: the IDs and the picture's slug.
static BY_ID: &[(u16, u16, &str)] = &[
    // Redragon Draconic Pro K530 ("Gaming KB").
    (0x258A, 0x0049, "redragon-k530"),
    // MageGee GK770 ("Gaming KB" as well).
    (0x04F3, 0x152E, "magegee-gk770"),
];

/// A name as words: lower case, with "+" spelt out so a 60HE+ isn't taken for a 60HE.
fn words(name: &str) -> Vec<String> {
    normalise(&name.replace('+', " plus ")).split_whitespace().map(str::to_string).collect()
}

/// The model of a keyboard, from its maker, product ID and the name it gives itself.
pub fn find(vendor: u16, pid: u16, name: &str) -> Option<&'static Model> {
    let of_vendor = || MODELS.iter().filter(move |m| m.vendors.is_empty() || m.vendors.contains(&vendor));
    // A keyboard that only calls itself something like "Gaming KB" is known by its IDs.
    if let Some((_, _, slug)) = BY_ID.iter().find(|(v, p, _)| (*v, *p) == (vendor, pid)) {
        return MODELS.iter().find(|m| m.pic == *slug);
    }
    let have = words(name);
    of_vendor().find(|m| m.names.iter().any(|n| n.split(' ').all(|w| have.iter().any(|h| h == w))))
}

// ---- What is connected ----

struct Found {
    /// The device path it was found on.
    key: String,
    name: String,
    model: Option<&'static Model>,
}

static FOUND: Mutex<Vec<Found>> = Mutex::new(Vec::new());
/// Maker and product ID (as one number) of the keyboard a key was last pressed on.
static LAST_USED: AtomicU32 = AtomicU32::new(0);
static LOOK: AtomicU8 = AtomicU8::new(2);

fn found() -> std::sync::MutexGuard<'static, Vec<Found>> {
    FOUND.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tells this module about a keyboard found some other way (a Logitech one behind a receiver,
/// which only gives its name over the receiver's own channel).
pub fn offer(key: &str, vendor: u16, name: &str) {
    let mut f = found();
    f.retain(|x| x.key != key);
    f.push(Found { key: key.to_string(), name: name.to_string(), model: find(vendor, 0, name) });
}

/// Forgets what was found on a device path that has gone.
pub fn forget(key: &str) {
    found().retain(|f| f.key != key);
}

/// How keyboards are shown (the setting on the Keyboard & mouse page).
pub fn look() -> KeyboardLook {
    match LOOK.load(Ordering::Relaxed) {
        0 => KeyboardLook::Standard,
        1 => KeyboardLook::Basic,
        _ => KeyboardLook::Realistic,
    }
}

pub fn set_look(look: KeyboardLook) {
    LOOK.store(look as u8, Ordering::Relaxed);
}

/// Dev aid: PADLOOM_SNAPSHOT_KEYBOARD=<name> acts as if that keyboard is plugged in.
fn forced() -> Option<&'static Model> {
    static FORCED: OnceLock<Option<&'static Model>> = OnceLock::new();
    *FORCED.get_or_init(|| {
        let name = std::env::var("PADLOOM_SNAPSHOT_KEYBOARD").ok()?;
        MODELS.iter().find(|m| normalise(m.name).contains(&normalise(&name)))
    })
}

/// The found keyboard typed on last, when more than one is connected; else the last known one.
fn pick(f: &[Found]) -> Option<&Found> {
    let last = LAST_USED.load(Ordering::Relaxed);
    let used = |x: &&Found| last != 0 && ids(&x.key).is_some_and(|(v, p)| (v as u32) << 16 | p as u32 == last);
    // A keyboard Padloom doesn't know is still named, so it can be picked by hand or reported.
    f.iter().find(|x| x.model.is_some() && used(x)).or_else(|| f.iter().rev().find(|x| x.model.is_some())).or_else(|| f.iter().find(used)).or(f.last())
}

/// A keyboard on a receiver that doesn't say what is paired with it, which the battery reading
/// can still name: the first connected device it found that is a known keyboard.
fn from_battery() -> Option<&'static Model> {
    crate::battery::connected_names().iter().filter(|(kind, _)| *kind == crate::battery::Kind::Keyboard).find_map(|(_, name)| {
        let have = words(name);
        MODELS.iter().find(|m| m.names.iter().any(|n| n.split(' ').all(|w| have.iter().any(|h| h == w))))
    })
}

/// The connected keyboard's model, when it is a known one.
pub fn current() -> Option<&'static Model> {
    let known = forced().or_else(|| pick(&found()).and_then(|x| x.model));
    known.or_else(from_battery)
}

/// The connected keyboard's name, whether it is a known model, and whether its pictures are in.
pub fn detected() -> Option<(String, bool, bool)> {
    if let Some(m) = forced() {
        return Some((m.name.to_string(), true, pic(m.pic).is_some()));
    }
    let f = found();
    let x = pick(&f);
    if let Some(m) = x.and_then(|x| x.model) {
        return Some((m.name.to_string(), true, pic(m.pic).is_some()));
    }
    let unknown = x.map(|x| x.name.clone());
    drop(f);
    from_battery().map(|m| (m.name.to_string(), true, pic(m.pic).is_some())).or(unknown.map(|n| (n, false, false)))
}

/// The keyboard picked by hand on the Keyboard & mouse page; empty leaves it to what is connected.
static CHOICE: Mutex<String> = Mutex::new(String::new());

pub fn set_choice(slug: &str) {
    let mut c = CHOICE.lock().unwrap_or_else(|e| e.into_inner());
    if *c != slug {
        *c = slug.to_string();
    }
}

/// The picture in use: the one picked by hand, else the connected keyboard's.
pub fn shown() -> Option<&'static Pic> {
    let chosen = pic(&CHOICE.lock().unwrap_or_else(|e| e.into_inner()));
    chosen.or_else(|| current().and_then(|m| pic_for(m.pic, uk_layout())))
}

/// Dev aid: PADLOOM_KEYBOARD_PIC=<folder>\<slug> shows the pictures `<slug>.png`,
/// `<slug>.basic.png` and `<slug>.keys.json` from that folder, whatever is plugged in. This is
/// how new pictures are tried before they are built in.
fn dev_art() -> Option<Arc<Art>> {
    static DEV: OnceLock<Option<Arc<Art>>> = OnceLock::new();
    DEV.get_or_init(|| {
        let stem = std::env::var("PADLOOM_KEYBOARD_PIC").ok()?;
        let read = |ext: &str| std::fs::read(format!("{stem}{ext}")).map_err(|e| format!("{stem}{ext}: {e}"));
        let art = (|| Art::decode(stem.rsplit(['\\', '/']).next().unwrap_or("dev"), &read(".png")?, &read(".basic.png")?, &String::from_utf8_lossy(&read(".keys.json")?)))();
        match art {
            Ok(a) => Some(Arc::new(a)),
            Err(e) => {
                eprintln!("PADLOOM_KEYBOARD_PIC: {e}");
                None
            }
        }
    })
    .clone()
}

fn art_of(pic: &'static Pic) -> Option<Arc<Art>> {
    static CACHE: Mutex<Vec<(&'static str, Option<Arc<Art>>)>> = Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, art)) = cache.iter().find(|(slug, _)| *slug == pic.slug) {
        return art.clone();
    }
    let art = Art::decode(pic.slug, &pic.real.open(), &pic.basic.open(), &pic.keys.text()).ok().map(Arc::new);
    // Only a few are ever looked at; the rest stay as they are in the app.
    if cache.len() >= 8 {
        cache.remove(0);
    }
    cache.push((pic.slug, art.clone()));
    art
}

/// The pictures of the keyboard in use, when there are any.
pub fn art() -> Option<Arc<Art>> {
    dev_art().or_else(|| shown().and_then(art_of))
}

/// How Padloom should draw keycaps right now: like the connected keyboard's, in the chosen look.
pub fn cap_style() -> CapStyle {
    let look = look();
    if look == KeyboardLook::Standard {
        return CapStyle::PLAIN;
    }
    art().map_or(CapStyle::PLAIN, |a| a.caps(look))
}

/// Starts looking for keyboards in the background. Safe to call every frame.
pub fn start() {
    static START: Once = Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-keyboards".into()).spawn(scan);
        let _ = std::thread::Builder::new().name("padloom-keyboard-used".into()).spawn(watch_use);
    });
}

fn scan() {
    let mut known: HashSet<String> = HashSet::new();
    loop {
        let paths = hid_paths();
        known.retain(|k| paths.contains(k));
        // Keyboards offered from elsewhere are dropped by whoever offered them.
        found().retain(|f| paths.contains(&f.key));
        for path in &paths {
            if known.contains(path) {
                continue;
            }
            let (Some((vid, pid)), Some(info)) = (ids(path), probe(path)) else { continue };
            known.insert(path.clone());
            // The keyboard collection itself (usage page 1, usage 6). A receiver calls itself
            // "USB Receiver"; what is paired with it is offered by the mouse module.
            // Many mice say they are keyboards too, for their extra buttons.
            if info.usage_page == 1 && info.usage == 6 && !info.product.is_empty() && crate::mice::find(vid, pid, &info.product).is_none() {
                let model = find(vid, pid, &info.product);
                let mut f = found();
                if !f.iter().any(|x| x.key == *path) {
                    f.push(Found { key: path.clone(), name: info.product, model });
                }
            }
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// Windows says which keyboard each key press came from; that is how two connected keyboards
/// (or a keyboard and a mouse that also calls itself one) are told apart.
fn watch_use() {
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::UI::Input::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == WM_INPUT {
            let mut header: RAWINPUTHEADER = unsafe { std::mem::zeroed() };
            let mut size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
            let got = unsafe { GetRawInputData(l as _, RID_HEADER, &mut header as *mut _ as _, &mut size, size) };
            // Keys Padloom sends itself come from no device at all.
            if got == size && !header.hDevice.is_null() {
                // Looking a keyboard up by name is slow; each one is only looked up once.
                thread_local!(static SEEN: std::cell::RefCell<Vec<(isize, u32)>> = const { std::cell::RefCell::new(Vec::new()) });
                let device = header.hDevice as isize;
                let id = SEEN.with(|seen| {
                    let mut seen = seen.borrow_mut();
                    if let Some((_, id)) = seen.iter().find(|(d, _)| *d == device) {
                        return *id;
                    }
                    let mut name = [0u16; 512];
                    let mut len = name.len() as u32;
                    let n = unsafe { GetRawInputDeviceInfoW(header.hDevice, RIDI_DEVICENAME, name.as_mut_ptr() as _, &mut len) };
                    let path = if n > 0 && (n as usize) <= name.len() { String::from_utf16_lossy(&name[..n as usize]) } else { String::new() };
                    let id = ids(&path).map_or(0, |(v, p)| (v as u32) << 16 | p as u32);
                    if seen.len() > 64 {
                        seen.clear();
                    }
                    seen.push((device, id));
                    id
                });
                if id != 0 {
                    LAST_USED.store(id, Ordering::Relaxed);
                }
            }
        }
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
    unsafe {
        // A hidden message-only window of a ready-made class, with our own message handler.
        let class = crate::platform::wide("STATIC");
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
        if hwnd.is_null() {
            return;
        }
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc as *const () as usize as isize);
        // Keyboards (usage page 1, usage 6), also while another window is in front.
        let want = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
        if RegisterRawInputDevices(&want, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32) == 0 {
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboards_are_known_by_name() {
        let name = |v, n: &str| find(v, 0, n).map(|m| m.name);
        assert_eq!(name(LOGITECH, "G915 TKL LIGHTSPEED Wireless RGB Mechanical Gaming Keyboard"), Some("Logitech G915 TKL"));
        assert_eq!(name(LOGITECH, "G915 WIRELESS RGB MECHANICAL GAMING KEYBOARD"), Some("Logitech G915 LIGHTSPEED"));
        assert_eq!(name(LOGITECH, "G915 X LIGHTSPEED TKL"), Some("Logitech G915 X LIGHTSPEED TKL"));
        assert_eq!(name(LOGITECH, "PRO X TKL"), Some("Logitech G PRO X TKL"));
        assert_eq!(name(LOGITECH, "PRO X TKL Gaming Keyboard"), Some("Logitech G PRO X TKL"));
        assert_eq!(name(RAZER, "Razer Huntsman V3 Pro Tenkeyless"), Some("Razer Huntsman V3 Pro TKL"));
        assert_eq!(name(RAZER, "Razer Huntsman V3 Pro"), Some("Razer Huntsman V3 Pro"));
        assert_eq!(name(RAZER, "Razer BlackWidow V4 75%"), Some("Razer BlackWidow V4 75%"));
        // A wireless board with a picture of its own, and the wired relatives it isn't.
        assert_eq!(name(CORSAIR, "CORSAIR K70 CORE TKL WIRELESS Gaming Keyboard"), Some("Corsair K70 Core TKL Wireless"));
        assert_eq!(name(CORSAIR, "CORSAIR K70 CORE RGB Gaming Keyboard"), Some("Corsair K70 CORE"));
        assert_eq!(name(CORSAIR, "CORSAIR K70 PRO MINI WIRELESS"), Some("Corsair K70 Pro Mini Wireless"));
        assert_eq!(name(CORSAIR, "CORSAIR K100 AIR WIRELESS"), Some("Corsair K100 Air Wireless"));
        assert_eq!(name(CORSAIR, "CORSAIR K100 RGB Optical-Mechanical Gaming Keyboard"), Some("Corsair K100 RGB"));
        assert_eq!(name(CORSAIR, "CORSAIR K57 RGB WIRELESS Gaming Keyboard"), Some("Corsair K57 RGB Wireless"));
        assert_eq!(name(CORSAIR, "CORSAIR MAKR 75"), Some("Corsair Makr 75"));
        assert_eq!(name(RAZER, "Razer BlackWidow V4 Mini HyperSpeed"), Some("Razer BlackWidow V4 Mini HyperSpeed"));
        assert_eq!(name(RAZER, "Razer BlackWidow V4 Tenkeyless HyperSpeed"), Some("Razer BlackWidow V4 Tenkeyless HyperSpeed"));
        assert_eq!(name(RAZER, "Razer BlackWidow V4"), Some("Razer BlackWidow V4"));
        assert_eq!(name(RAZER, "Razer BlackWidow V3 Pro"), Some("Razer BlackWidow V3 Pro"));
        assert_eq!(name(RAZER, "Razer BlackWidow V3"), Some("Razer BlackWidow V3"));
        assert_eq!(name(RAZER, "Razer Joro"), Some("Razer Joro"));
        // A plus is part of the name, and so is what comes in brackets after it.
        assert_eq!(name(WOOTING, "Wooting 60HE+"), Some("Wooting 60HE+"));
        assert_eq!(name(WOOTING, "Wooting 60HE (ARM)"), Some("Wooting 60HE"));
        assert_eq!(name(WOOTING, "Wooting 60HE v2"), Some("Wooting 60HE v2"));
        assert_eq!(name(WOOTING, "Wooting Two HE"), Some("Wooting Two HE"));
        // Makers Padloom has no ID for are known by name alone.
        assert_eq!(name(0x1234, "HyperX Alloy Origins Core"), Some("HyperX Alloy Origins Core"));
        // Redragon: by model number, or by name next to "Redragon".
        assert_eq!(name(0x258A, "Redragon K552"), Some("Redragon Kumara K552"));
        assert_eq!(name(0x0C45, "Redragon KUMARA Gaming Keyboard"), Some("Redragon Kumara K552"));
        assert_eq!(name(0x258A, "Redragon Fizz Pro K616"), Some("Redragon Fizz Pro K616"));
        assert_eq!(name(0x258A, "Redragon Fizz Pro"), Some("Redragon Fizz Pro K616"));
        assert_eq!(name(0x258A, "K617 FIZZ"), Some("Redragon Fizz K617"));
        assert_eq!(name(0x258A, "Redragon Magic Wand SE"), Some("Redragon Magic Wand SE K655"));
        // Four keyboards are called Horus: only the number tells them apart.
        assert_eq!(name(0x258A, "Redragon Horus"), None);
        assert_eq!(name(0x258A, "Redragon Horus K621"), Some("Redragon Horus K621"));
        assert_eq!(name(0x258A, "USB Gaming Keyboard"), None);
        // One that only says "Gaming KB" is known by its IDs, and only by both of them.
        assert_eq!(find(0x258A, 0x0049, "Gaming KB").map(|m| m.name), Some("Redragon Draconic K530"));
        assert_eq!(find(0x258A, 0x0050, "Gaming KB").map(|m| m.name), None);
        assert_eq!(find(0x046D, 0x0049, "Gaming KB").map(|m| m.name), None);
        assert_eq!(find(0x04F3, 0x152E, "Gaming KB").map(|m| m.name), Some("MageGee GK770"));
        assert_eq!(find(0x04F3, 0x0049, "Gaming KB").map(|m| m.name), None);
        for (_, _, slug) in BY_ID {
            assert!(MODELS.iter().any(|m| m.pic == *slug), "{slug}");
        }
        assert_eq!(name(STEELSERIES, "SteelSeries Apex Pro"), Some("SteelSeries Apex Pro"));
        // Another maker's keyboard with a familiar name, a mouse, and nothing at all.
        assert_eq!(name(CORSAIR, "G915"), None);
        assert_eq!(name(LOGITECH, "G502 X"), None);
        assert_eq!(name(LOGITECH, "PRO X SUPERLIGHT 2"), Some("Logitech G PRO X"), "told apart from mice where keyboards are looked for");
        assert_eq!(name(RAZER, ""), None);
        // Every model is found by each of its own names, not hidden behind an earlier one, and
        // has a picture, but for the ones there is none of yet.
        let none = ["magegee-gk770"];
        for m in MODELS {
            for n in m.names {
                assert_eq!(find(m.vendors.first().copied().unwrap_or(0), 0, n).map(|f| f.name), Some(m.name), "{n}");
            }
            assert_eq!(pic(m.pic).is_none(), none.contains(&m.pic), "{}", m.name);
        }
    }

    #[test]
    fn a_uk_keyboard_gets_its_uk_picture() {
        assert_eq!(pic_for("wooting-60he", true).map(|p| p.slug), Some("wooting-60he-uk"));
        assert_eq!(pic_for("wooting-60he", false).map(|p| p.slug), Some("wooting-60he"));
        // No UK version drawn: the ordinary one.
        assert_eq!(pic_for("razer-huntsman-mini", true).map(|p| p.slug), Some("razer-huntsman-mini"));
        assert!(pic_for("no-such-keyboard", true).is_none());
    }

    fn sample_plan() -> &'static str {
        r#"{"keys":[
            {"vk":65,"x":0.10,"y":0.20,"w":0.20,"h":0.50},
            {"vk":83,"x":0.40,"y":0.20,"w":0.20,"h":0.50},
            {"vk":0,"x":0.70,"y":0.20,"w":0.20,"h":0.50},
            {"vk":68,"x":0.90,"y":0.20,"w":0.20,"h":0.50}],
          "caps_basic":{"body":[10,20,30],"round":9.0}}"#
    }

    #[test]
    fn a_plan_places_keys_and_drops_bad_ones() {
        let plan = Plan::parse(sample_plan()).unwrap();
        // The key with no code and the one hanging off the picture are gone.
        assert_eq!(plan.keys.iter().map(|k| k.vk).collect::<Vec<_>>(), [65, 83]);
        // A style may give only what differs; nonsense is brought back into range.
        let caps = plan.caps_basic.unwrap();
        assert_eq!((caps.body, caps.label, caps.round), ([10, 20, 30], CapStyle::PLAIN.label, 0.5));
        assert!(plan.caps.is_none());
        assert!(Plan::parse(r#"{"keys":[]}"#).is_err() && Plan::parse("not json").is_err());
    }

    fn png(img: &image::RgbaImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// A 200 x 100 board with the two keys of `sample_plan`, each with a small legend.
    fn board(cap: [u8; 3], legend: [u8; 3]) -> image::RgbaImage {
        let mut img = image::RgbaImage::from_pixel(200, 100, image::Rgba([12, 12, 14, 255]));
        for x0 in [20u32, 80] {
            for y in 20..70 {
                for x in x0..x0 + 40 {
                    let print = (40..50).contains(&y) && (x0 + 14..x0 + 26).contains(&x);
                    let c = if print { legend } else { cap };
                    img.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]));
                }
            }
        }
        img
    }

    #[test]
    fn keycap_style_is_read_off_the_picture() {
        let plan = Plan::parse(sample_plan()).unwrap();
        // Dark caps with light print, and the other way round.
        let dark = CapStyle::sample(&board([40, 42, 48], [240, 240, 240]), &plan.keys);
        assert_eq!((dark.body, dark.label), ([40, 42, 48], [240, 240, 240]));
        let light = CapStyle::sample(&board([230, 230, 226], [30, 60, 200]), &plan.keys);
        assert_eq!((light.body, light.label), ([230, 230, 226], [30, 60, 200]));
        // Blank caps still get a legend that reads.
        let blank = CapStyle::sample(&board([240, 240, 240], [240, 240, 240]), &plan.keys);
        assert_eq!((blank.body, blank.label), ([240, 240, 240], [30, 30, 34]));
        assert_eq!(CapStyle::sample(&image::RgbaImage::new(4, 4), &plan.keys), CapStyle::PLAIN);
    }

    #[test]
    fn pictures_decode_into_both_looks() {
        let (real, basic) = (board([200, 40, 40], [255, 255, 255]), board([60, 60, 66], [200, 200, 200]));
        let art = Art::decode("test", &png(&real), &png(&basic), sample_plan()).unwrap();
        assert!(art.image(KeyboardLook::Standard).is_none() && art.image(KeyboardLook::Basic).is_some());
        // The realistic style is read off its picture; the basic one was given in the plan.
        assert_eq!(art.caps(KeyboardLook::Realistic).body, [200, 40, 40]);
        assert_eq!(art.caps(KeyboardLook::Basic).body, [10, 20, 30]);
        assert_eq!(art.caps(KeyboardLook::Standard), CapStyle::PLAIN);
        // Two pictures of different shapes can't share one plan.
        let tall = image::RgbaImage::from_pixel(100, 100, image::Rgba([0, 0, 0, 255]));
        assert!(Art::decode("test", &png(&real), &png(&tall), sample_plan()).is_err());
        assert!(Art::decode("test", b"nope", &png(&basic), sample_plan()).is_err());
    }

    #[test]
    fn every_built_in_keyboard_picture_is_sound() {
        let size = |png: &[u8]| image::ImageReader::new(std::io::Cursor::new(png)).with_guessed_format().unwrap().into_dimensions().unwrap();
        let mut slugs = HashSet::new();
        for (i, pic) in PICS.iter().enumerate() {
            assert!(slugs.insert(pic.slug), "{} twice", pic.slug);
            // One plan places the keys in both pictures.
            assert_eq!(size(&pic.real.open()), size(&pic.basic.open()), "{}", pic.slug);
            let plan = Plan::parse(&pic.keys.text()).unwrap_or_else(|e| panic!("{}: {e}", pic.slug));
            let raw: serde_json::Value = serde_json::from_str(&pic.keys.text()).unwrap();
            assert_eq!(plan.keys.len(), raw["keys"].as_array().unwrap().len(), "{}: a key was dropped", pic.slug);
            assert!(plan.caps.is_some() && plan.caps_basic.is_some(), "{}", pic.slug);
            // A one-handed keypad has a few dozen keys; anything else has the keys every game uses.
            if plan.keys.len() > 40 {
                for vk in [0x1B, 0x0D, 0x20, 0x41, 0x57, 0x53, 0x44] {
                    assert!(plan.keys.iter().any(|k| k.vk == vk), "{}: no key {vk:#x}", pic.slug);
                }
            }
            // Only Enter comes in two pieces (a UK Enter) or twice (the number pad's).
            let mut seen = HashSet::new();
            for k in &plan.keys {
                assert!(seen.insert(k.vk) || k.vk == 0x0D, "{}: key {:#x} twice", pic.slug, k.vk);
            }
            // Decoding every picture takes a while; a spread of them is enough here.
            if i % 16 == 0 {
                Art::decode(pic.slug, &pic.real.open(), &pic.basic.open(), &pic.keys.text()).unwrap_or_else(|e| panic!("{}: {e}", pic.slug));
            }
        }
    }
}
