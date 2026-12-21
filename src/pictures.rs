//! User-supplied controller pictures. Each model (DualSense, Edge, DS4, Xbox, Switch) can use the
//! built-in drawing or a picture the user imports from a file or a link. Pressed buttons light up
//! where the user marked them on the picture. Stored in %APPDATA%\Padloom\pictures.

use crate::model::{ControllerKind, Element};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

const MAX_BYTES: u64 = 25 * 1024 * 1024;
const MAX_SIDE: u32 = 2400;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum PictureModel {
    DualSense,
    DualSenseEdge,
    DualShock4,
    Xbox,
    SwitchPro,
    EightBitDo2C,
    GameSirCyclone2,
}

/// The connected controller's name, when it is one of the Xbox-style controllers with a picture
/// of its own: 0 for none of them.
static NAMED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

impl PictureModel {
    pub const ALL: [PictureModel; 7] = [PictureModel::DualSense, PictureModel::DualSenseEdge, PictureModel::DualShock4, PictureModel::Xbox, PictureModel::SwitchPro, PictureModel::EightBitDo2C, PictureModel::GameSirCyclone2];

    /// A controller Windows lists as an Xbox one, known by the name it or the battery reading gives.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.to_lowercase();
        if name.contains("8bitdo") && name.contains("ultimate 2c") && !name.contains("idle") {
            Some(PictureModel::EightBitDo2C)
        } else if name.contains("cyclone 2") {
            Some(PictureModel::GameSirCyclone2)
        } else {
            None
        }
    }

    /// Says which controller is connected, so `from_kind` can draw it rather than a plain Xbox one.
    /// Dev aid: PADLOOM_SNAPSHOT_PAD=<name> draws that controller whatever is connected.
    pub fn set_pad_name(name: &str) {
        static FORCED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        let name = FORCED.get_or_init(|| std::env::var("PADLOOM_SNAPSHOT_PAD").ok()).as_deref().unwrap_or(name);
        let n = match Self::named(name) {
            Some(PictureModel::EightBitDo2C) => 1,
            Some(PictureModel::GameSirCyclone2) => 2,
            _ => 0,
        };
        NAMED.store(n, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn from_kind(kind: ControllerKind, edge: bool) -> Self {
        match kind {
            ControllerKind::PlayStation if edge => PictureModel::DualSenseEdge,
            ControllerKind::PlayStation => PictureModel::DualSense,
            ControllerKind::PlayStation4 => PictureModel::DualShock4,
            ControllerKind::Xbox => match NAMED.load(std::sync::atomic::Ordering::Relaxed) {
                1 => PictureModel::EightBitDo2C,
                2 => PictureModel::GameSirCyclone2,
                _ => PictureModel::Xbox,
            },
            ControllerKind::Nintendo => PictureModel::SwitchPro,
        }
    }

    /// Button layout and labels this picture uses.
    pub fn kind(self) -> ControllerKind {
        match self {
            PictureModel::DualSense | PictureModel::DualSenseEdge => ControllerKind::PlayStation,
            PictureModel::DualShock4 => ControllerKind::PlayStation4,
            PictureModel::Xbox | PictureModel::EightBitDo2C | PictureModel::GameSirCyclone2 => ControllerKind::Xbox,
            PictureModel::SwitchPro => ControllerKind::Nintendo,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            PictureModel::DualSense => "dualsense",
            PictureModel::DualSenseEdge => "dualsense-edge",
            PictureModel::DualShock4 => "dualshock4",
            PictureModel::Xbox => "xbox",
            PictureModel::SwitchPro => "switch-pro",
            PictureModel::EightBitDo2C => "8bitdo-ultimate-2c",
            PictureModel::GameSirCyclone2 => "gamesir-cyclone-2",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PictureModel::DualSense => "DualSense (PS5)",
            PictureModel::DualSenseEdge => "DualSense Edge",
            PictureModel::DualShock4 => "DualShock 4 (PS4)",
            PictureModel::Xbox => "Xbox",
            PictureModel::SwitchPro => "Switch Pro",
            PictureModel::EightBitDo2C => "8BitDo Ultimate 2C",
            PictureModel::GameSirCyclone2 => "GameSir Cyclone 2",
        }
    }
}

/// A marked spot on the picture, as fractions of the picture's width (x, r) and height (y).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Mark {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// Exact outline (corners as fractions of width/height) for parts colour can't separate, like the touchpad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poly: Option<Vec<[f32; 2]>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Picture {
    /// File name inside the pictures folder.
    pub file: String,
    /// Element key (see [`element_key`]) to its spot on the picture.
    pub marks: BTreeMap<String, Mark>,
    /// Bumped on every change so cached textures reload.
    pub version: u32,
    /// Same picture with its plain background made transparent (same size), for the overlay.
    pub cutout_file: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Pictures {
    pub models: BTreeMap<PictureModel, Picture>,
}

pub fn element_key(e: Element) -> String {
    format!("{e:?}")
}

pub fn dir() -> PathBuf {
    crate::storage::root().join("pictures")
}

fn index_path() -> PathBuf {
    dir().join("pictures.json")
}

pub fn load() -> Pictures {
    try_load().unwrap_or_default()
}

/// Reads the index. No index yet is not an error (no pictures set); anything else is.
pub fn try_load() -> Result<Pictures, String> {
    match std::fs::read_to_string(index_path()) {
        Ok(t) => serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("{} is unreadable: {e}", index_path().display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Pictures::default()),
        Err(e) => Err(format!("Can't read {}: {e}", index_path().display())),
    }
}

/// Appends a line to %APPDATA%\Padloom\padloom.log (kept small).
pub fn log(msg: &str) {
    let path = crate::storage::root().join("padloom.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(f, "[{stamp}] {msg}");
    }
}

pub fn save(p: &Pictures) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(p).map_err(|e| e.to_string())?;
    let tmp = index_path().with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, index_path()).map_err(|e| e.to_string())
}

/// Modification stamp of the index, so other processes (the overlay) notice changes.
pub fn stamp() -> Option<std::time::SystemTime> {
    std::fs::metadata(index_path()).and_then(|m| m.modified()).ok()
}

pub fn path_of(p: &Picture) -> PathBuf {
    dir().join(&p.file)
}

/// The file to show: the background-removed copy when asked for and available, else the original.
pub fn display_path(p: &Picture, cutout: bool) -> PathBuf {
    match (&p.cutout_file, cutout) {
        (Some(f), true) => dir().join(f),
        _ => path_of(p),
    }
}

/// Downloads an image from a link (http or https), refusing anything over 25 MB.
pub fn download(url: &str) -> Result<Vec<u8>, String> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Links must start with https:// or http://".into());
    }
    let resp = crate::updater::agent()?.get(url).call().map_err(|e| format!("Download failed: {e}"))?;
    if let Some(len) = resp.header("Content-Length").and_then(|l| l.parse::<u64>().ok()) {
        if len > MAX_BYTES {
            return Err("That image is over 25 MB".into());
        }
    }
    let mut bytes = Vec::new();
    use std::io::Read;
    resp.into_reader().take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| format!("Download failed: {e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("That image is over 25 MB".into());
    }
    Ok(bytes)
}

pub struct Imported {
    /// The picture as imported (only resized if it was over 2400 px).
    pub original: image::RgbaImage,
    /// The original file's bytes and extension, kept untouched when no resize was needed.
    pub raw: Option<(Vec<u8>, &'static str)>,
    /// A same-size copy with the plain background made transparent, when it has one.
    pub cutout: Option<image::RgbaImage>,
}

/// Decodes PNG/JPEG/WebP bytes. The picture itself is never altered; when it sits on a plain
/// backdrop, a separate same-size copy with that backdrop removed is made for the overlay.
pub fn process(bytes: &[u8]) -> Result<Imported, String> {
    let format = image::guess_format(bytes).ok();
    let img = image::load_from_memory(bytes).map_err(|_| "That isn't a PNG, JPEG or WebP image".to_string())?;
    let mut img = img.to_rgba8();
    let mut resized = false;
    if img.width() > MAX_SIDE || img.height() > MAX_SIDE {
        let s = MAX_SIDE as f32 / img.width().max(img.height()) as f32;
        img = image::imageops::resize(&img, (img.width() as f32 * s) as u32, (img.height() as f32 * s) as u32, image::imageops::FilterType::Lanczos3);
        resized = true;
    }
    if img.width() < 16 || img.height() < 16 {
        return Err("That image is too small".into());
    }
    let ext = match format {
        Some(image::ImageFormat::Png) => Some("png"),
        Some(image::ImageFormat::Jpeg) => Some("jpg"),
        Some(image::ImageFormat::WebP) => Some("webp"),
        _ => None,
    };
    let raw = if resized { None } else { ext.map(|e| (bytes.to_vec(), e)) };
    let mut cut = img.clone();
    let cutout = remove_solid_background(&mut cut).then_some(cut);
    Ok(Imported { original: img, raw, cutout })
}

/// Saves a picture for `model`, replacing any earlier one. Marks are cleared unless kept.
pub fn store(pics: &mut Pictures, model: PictureModel, im: &Imported, keep_marks: bool) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let old = pics.models.get(&model).cloned();
    let file = match &im.raw {
        Some((bytes, ext)) => {
            let f = format!("{}.{ext}", model.slug());
            std::fs::write(dir().join(&f), bytes).map_err(|e| format!("Could not save the picture: {e}"))?;
            f
        }
        None => {
            let f = format!("{}.png", model.slug());
            im.original.save(dir().join(&f)).map_err(|e| format!("Could not save the picture: {e}"))?;
            f
        }
    };
    let cutout_file = match &im.cutout {
        Some(c) => {
            let f = format!("{}-cutout.png", model.slug());
            c.save(dir().join(&f)).map_err(|e| format!("Could not save the picture: {e}"))?;
            Some(f)
        }
        None => None,
    };
    if let Some(o) = &old {
        for f in std::iter::once(&o.file).chain(o.cutout_file.iter()) {
            if *f != file && Some(f) != cutout_file.as_ref() {
                let _ = std::fs::remove_file(dir().join(f));
            }
        }
    }
    let entry = pics.models.entry(model).or_default();
    entry.file = file;
    entry.cutout_file = cutout_file;
    entry.version += 1;
    if !keep_marks {
        entry.marks.clear();
    }
    save(pics)
}

pub fn remove(pics: &mut Pictures, model: PictureModel) -> Result<(), String> {
    if let Some(p) = pics.models.remove(&model) {
        let _ = std::fs::remove_file(path_of(&p));
        if let Some(c) = &p.cutout_file {
            let _ = std::fs::remove_file(dir().join(c));
        }
    }
    save(pics)
}

fn close(a: &image::Rgba<u8>, b: [u8; 3], tol: i32) -> bool {
    (a[0] as i32 - b[0] as i32).abs() <= tol && (a[1] as i32 - b[1] as i32).abs() <= tol && (a[2] as i32 - b[2] as i32).abs() <= tol
}

/// Flood-fills from the border through pixels matching the most common border colour and makes
/// them transparent. Does nothing (returns false) when the border isn't mostly one colour
/// (photos, gradients) or the image already has transparency.
pub fn remove_solid_background(img: &mut image::RgbaImage) -> bool {
    let (w, h) = img.dimensions();
    let mut border: Vec<(u32, u32)> = Vec::new();
    for x in 0..w {
        border.push((x, 0));
        border.push((x, h - 1));
    }
    for y in 0..h {
        border.push((0, y));
        border.push((w - 1, y));
    }
    if border.iter().filter(|&&(x, y)| img.get_pixel(x, y)[3] < 250).count() * 2 > border.len() {
        return false; // already transparent around the edges
    }
    let mut counts: BTreeMap<[u8; 3], usize> = BTreeMap::new();
    for &(x, y) in &border {
        let p = img.get_pixel(x, y);
        *counts.entry([p[0] & 0xFC, p[1] & 0xFC, p[2] & 0xFC]).or_default() += 1;
    }
    let Some((&key, &n)) = counts.iter().max_by_key(|(_, c)| **c) else { return false };
    if n * 10 < border.len() * 7 {
        return false; // border isn't a solid colour
    }
    // Average the exact border colour within that bucket.
    let mut sum = [0u64; 3];
    let mut cnt = 0u64;
    for &(x, y) in &border {
        let p = img.get_pixel(x, y);
        if [p[0] & 0xFC, p[1] & 0xFC, p[2] & 0xFC] == key {
            for i in 0..3 {
                sum[i] += p[i] as u64;
            }
            cnt += 1;
        }
    }
    let bg = [(sum[0] / cnt) as u8, (sum[1] / cnt) as u8, (sum[2] / cnt) as u8];
    const TOL: i32 = 3;
    let mut seen = vec![false; (w * h) as usize];
    let mut stack: Vec<(u32, u32)> = border.into_iter().filter(|&(x, y)| close(img.get_pixel(x, y), bg, TOL)).collect();
    while let Some((x, y)) = stack.pop() {
        let i = (y * w + x) as usize;
        if seen[i] || !close(img.get_pixel(x, y), bg, TOL) {
            continue;
        }
        seen[i] = true;
        if x > 0 {
            stack.push((x - 1, y));
        }
        if x + 1 < w {
            stack.push((x + 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if y + 1 < h {
            stack.push((x, y + 1));
        }
    }
    // Clear the background, and soften the one-pixel rim next to it so edges aren't jagged.
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if seen[i] {
                img.get_pixel_mut(x, y)[3] = 0;
                continue;
            }
            let near_bg = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                nx >= 0 && ny >= 0 && (nx as u32) < w && (ny as u32) < h && seen[(ny as u32 * w + nx as u32) as usize]
            });
            if near_bg {
                let p = img.get_pixel_mut(x, y);
                // How far this pixel is from the background colour decides how opaque it stays.
                let d = (0..3).map(|c| (p[c] as i32 - bg[c] as i32).abs()).max().unwrap_or(255);
                p[3] = (p[3] as i32 * (d * 6).clamp(96, 255) / 255) as u8;
            }
        }
    }
    true
}

/// Alpha mask of the button around (cx, cy): returns (x, y, width, height, alpha per pixel).
/// Grows from pixels near the middle that match the button's main colour, up to 1.4 × the marked
/// radius, then fills enclosed holes (printed symbols, dots). Falls back to the marked circle when
/// the picture gives no clear shape there.
pub fn button_mask(img: &image::RgbaImage, cx: f32, cy: f32, r: f32, wide: bool) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    let (w, h) = img.dimensions();
    let r = r.max(2.0);
    // Wide parts (the touchpad) reach far past the marked circle so the whole surface lights up.
    let lim = if wide { r * 2.6 } else { r * 1.4 };
    let x0 = ((cx - lim).floor().max(0.0)) as u32;
    let y0 = ((cy - lim).floor().max(0.0)) as u32;
    let x1 = ((cx + lim).ceil() as u32).min(w.saturating_sub(1));
    let y1 = ((cy + lim).ceil() as u32).min(h.saturating_sub(1));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let idx = |x: u32, y: u32| ((y - y0) * bw + (x - x0)) as usize;
    let d2 = |x: u32, y: u32| (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2);

    // Main colour: median of opaque pixels within 0.6 r.
    let mut chans: [Vec<u8>; 3] = Default::default();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let p = img.get_pixel(x, y);
            if p[3] > 200 && d2(x, y) <= (r * 0.6).powi(2) {
                for c in 0..3 {
                    chans[c].push(p[c]);
                }
            }
        }
    }
    if chans[0].is_empty() {
        return None;
    }
    let mut med = [0u8; 3];
    for c in 0..3 {
        chans[c].sort_unstable();
        med[c] = chans[c][chans[c].len() / 2];
    }
    // Tolerance from contrast: half the difference between the button colour and what surrounds
    // the mark (a ring at 1.15-1.4 r), so low-contrast buttons on dark bodies don't spill over.
    let mut ring: [Vec<u8>; 3] = Default::default();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = d2(x, y);
            let p = img.get_pixel(x, y);
            if p[3] > 200 && d >= (r * 1.15).powi(2) && d <= lim * lim {
                for c in 0..3 {
                    ring[c].push(p[c]);
                }
            }
        }
    }
    let tol: i32 = if ring[0].is_empty() {
        16
    } else {
        let mut diff = 0;
        for c in 0..3 {
            ring[c].sort_unstable();
            diff = diff.max((ring[c][ring[c].len() / 2] as i32 - med[c] as i32).abs());
        }
        (diff / 2).clamp(4, 16)
    };
    let matches = |x: u32, y: u32| {
        let p = img.get_pixel(x, y);
        p[3] > 120 && (0..3).all(|c| (p[c] as i32 - med[c] as i32).abs() <= tol) && d2(x, y) <= lim * lim
    };

    let mut inside = vec![false; (bw * bh) as usize];
    let mut stack: Vec<(u32, u32)> = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            if d2(x, y) <= (r * 0.6).powi(2) && matches(x, y) {
                stack.push((x, y));
            }
        }
    }
    while let Some((x, y)) = stack.pop() {
        let i = idx(x, y);
        if inside[i] || !matches(x, y) {
            continue;
        }
        inside[i] = true;
        if x > x0 {
            stack.push((x - 1, y));
        }
        if x < x1 {
            stack.push((x + 1, y));
        }
        if y > y0 {
            stack.push((x, y - 1));
        }
        if y < y1 {
            stack.push((x, y + 1));
        }
    }

    // Fill holes: anything not reachable from the box edge without crossing the region.
    let mut outside = vec![false; (bw * bh) as usize];
    let mut stack: Vec<(u32, u32)> = Vec::new();
    for x in x0..=x1 {
        stack.push((x, y0));
        stack.push((x, y1));
    }
    for y in y0..=y1 {
        stack.push((x0, y));
        stack.push((x1, y));
    }
    while let Some((x, y)) = stack.pop() {
        let i = idx(x, y);
        if outside[i] || inside[i] {
            continue;
        }
        outside[i] = true;
        if x > x0 {
            stack.push((x - 1, y));
        }
        if x < x1 {
            stack.push((x + 1, y));
        }
        if y > y0 {
            stack.push((x, y - 1));
        }
        if y < y1 {
            stack.push((x, y + 1));
        }
    }
    let region: Vec<bool> = (0..inside.len()).map(|i| inside[i] || !outside[i]).collect();
    let count = region.iter().filter(|v| **v).count() as f32;
    let disc = std::f32::consts::PI * r * r;
    let region = if count < disc * 0.2 || count > disc * if wide { 9.0 } else { 3.5 } {
        // No clear shape: use the marked circle, clipped to the picture.
        let mut v = vec![false; region.len()];
        for y in y0..=y1 {
            for x in x0..=x1 {
                v[idx(x, y)] = d2(x, y) <= r * r && img.get_pixel(x, y)[3] > 120;
            }
        }
        v
    } else {
        region
    };

    // Soft one-pixel edge.
    let mut alpha = vec![0u8; region.len()];
    for y in y0..=y1 {
        for x in x0..=x1 {
            let i = idx(x, y);
            if !region[i] {
                continue;
            }
            let edge = (x == x0 || x == x1 || y == y0 || y == y1)
                || !region[idx(x - 1, y)]
                || !region[idx(x + 1, y)]
                || !region[idx(x, y - 1)]
                || !region[idx(x, y + 1)];
            alpha[i] = if edge { 150 } else { 255 };
        }
    }
    Some((x0, y0, bw, bh, alpha))
}

/// Alpha mask of a symbol printed on a button, such as the logo on the home button: every part of
/// it, whatever its shades, and nothing of the button under it. Finds the plain colour the symbol
/// sits on, then takes what stands out from it and is joined to the middle of the mark. None when
/// there is no clear symbol there.
pub fn logo_mask(img: &image::RgbaImage, cx: f32, cy: f32, r: f32) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    let (w, h) = img.dimensions();
    let r = r.max(2.0);
    let lim = r * 1.25;
    let x0 = ((cx - lim).floor().max(0.0)) as u32;
    let y0 = ((cy - lim).floor().max(0.0)) as u32;
    let x1 = ((cx + lim).ceil() as u32).min(w.saturating_sub(1));
    let y1 = ((cy + lim).ceil() as u32).min(h.saturating_sub(1));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let idx = |x: u32, y: u32| ((y - y0) * bw + (x - x0)) as usize;
    let d2 = |x: u32, y: u32| (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2);

    // The colour under the symbol: the most common one inside the mark.
    let mut buckets: std::collections::HashMap<[u8; 3], (u32, [u32; 3])> = std::collections::HashMap::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let p = img.get_pixel(x, y);
            if p[3] > 200 && d2(x, y) <= r * r {
                let e = buckets.entry([p[0] >> 3, p[1] >> 3, p[2] >> 3]).or_default();
                e.0 += 1;
                for c in 0..3 {
                    e.1[c] += p[c] as u32;
                }
            }
        }
    }
    let (n, sum) = buckets.values().max_by_key(|v| v.0).copied()?;
    let under = [(sum[0] / n) as i32, (sum[1] / n) as i32, (sum[2] / n) as i32];
    let diff = |x: u32, y: u32| {
        let p = img.get_pixel(x, y);
        if p[3] <= 120 || d2(x, y) > lim * lim {
            return 0;
        }
        (0..3).map(|c| (p[c] as i32 - under[c]).abs()).max().unwrap_or(0)
    };
    const CLEAR: i32 = 14;

    let mut region = vec![false; (bw * bh) as usize];
    let mut stack: Vec<(u32, u32)> = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            if d2(x, y) <= (r * 0.6).powi(2) && diff(x, y) >= CLEAR {
                stack.push((x, y));
            }
        }
    }
    while let Some((x, y)) = stack.pop() {
        let i = idx(x, y);
        if region[i] || diff(x, y) < CLEAR {
            continue;
        }
        region[i] = true;
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx >= x0 && nx <= x1 && ny >= y0 && ny <= y1 {
                stack.push((nx, ny));
            }
        }
    }
    let count = region.iter().filter(|v| **v).count() as f32;
    let disc = std::f32::consts::PI * r * r;
    if count < disc * 0.05 || count > disc * 0.8 {
        return None;
    }
    // Soft edge: the fainter pixels right next to the symbol light up in proportion.
    let mut alpha = vec![0u8; region.len()];
    for y in y0..=y1 {
        for x in x0..=x1 {
            let i = idx(x, y);
            if region[i] {
                alpha[i] = 255;
                continue;
            }
            let near = (x > x0 && region[idx(x - 1, y)]) || (x < x1 && region[idx(x + 1, y)]) || (y > y0 && region[idx(x, y - 1)]) || (y < y1 && region[idx(x, y + 1)]);
            if near {
                alpha[i] = (diff(x, y) * 255 / CLEAR).clamp(0, 255) as u8;
            }
        }
    }
    Some((x0, y0, bw, bh, alpha))
}

/// Alpha mask of a polygon given in pixel coordinates: (x, y, width, height, alpha per pixel),
/// with 4x4 supersampling for smooth edges.
pub fn polygon_mask(pts: &[[f32; 2]], w: u32, h: u32) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    if pts.len() < 3 {
        return None;
    }
    let minx = pts.iter().map(|p| p[0]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
    let miny = pts.iter().map(|p| p[1]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
    let maxx = (pts.iter().map(|p| p[0]).fold(f32::MIN, f32::max).ceil() as u32).min(w.saturating_sub(1));
    let maxy = (pts.iter().map(|p| p[1]).fold(f32::MIN, f32::max).ceil() as u32).min(h.saturating_sub(1));
    if maxx <= minx || maxy <= miny {
        return None;
    }
    let inside = |x: f32, y: f32| {
        let mut c = false;
        let n = pts.len();
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + n - 1) % n]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                c = !c;
            }
        }
        c
    };
    let (bw, bh) = (maxx - minx + 1, maxy - miny + 1);
    let mut alpha = vec![0u8; (bw * bh) as usize];
    for y in 0..bh {
        for x in 0..bw {
            let mut hits = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    if inside((minx + x) as f32 + (sx as f32 + 0.5) / 4.0, (miny + y) as f32 + (sy as f32 + 0.5) / 4.0) {
                        hits += 1;
                    }
                }
            }
            alpha[(y * bw + x) as usize] = (hits * 255 / 16) as u8;
        }
    }
    Some((minx, miny, bw, bh, alpha))
}

/// Built-in pictures: bev's four controller images, with their button spots. Switch Pro uses the
/// Xbox picture (same button positions).
const BUNDLED_MARKS: &str = include_str!("../assets/controllers/marks.json");

pub fn bundled_bytes(model: PictureModel) -> &'static [u8] {
    match model {
        PictureModel::DualSense => include_bytes!("../assets/controllers/dualsense.png"),
        PictureModel::DualSenseEdge => include_bytes!("../assets/controllers/dualsense-edge.png"),
        PictureModel::DualShock4 => include_bytes!("../assets/controllers/dualshock4.png"),
        PictureModel::Xbox | PictureModel::SwitchPro => include_bytes!("../assets/controllers/xbox.png"),
        PictureModel::EightBitDo2C => include_bytes!("../assets/controllers/8bitdo-ultimate-2c.png"),
        PictureModel::GameSirCyclone2 => include_bytes!("../assets/controllers/gamesir-cyclone-2.png"),
    }
}

fn bundled_slug(model: PictureModel) -> &'static str {
    match model {
        PictureModel::SwitchPro => "xbox",
        m => m.slug(),
    }
}

const BUNDLED_PREFIX: &str = "bundled:";

/// The built-in picture for a model, as a `Picture` whose file points inside the app.
pub fn bundled(model: PictureModel) -> Picture {
    let all: BTreeMap<String, BTreeMap<String, Mark>> = serde_json::from_str(BUNDLED_MARKS).unwrap_or_default();
    Picture {
        file: format!("{BUNDLED_PREFIX}{}", bundled_slug(model)),
        marks: all.get(bundled_slug(model)).cloned().unwrap_or_default(),
        version: 0,
        cutout_file: Some(format!("{BUNDLED_PREFIX}{}-cutout", bundled_slug(model))),
    }
}

pub fn is_bundled(p: &Picture) -> bool {
    p.file.starts_with(BUNDLED_PREFIX)
}

/// Decodes a picture (bundled or the user's), optionally the background-removed copy.
pub fn load_rgba(p: &Picture, model: PictureModel, cutout: bool) -> Result<image::RgbaImage, String> {
    if is_bundled(p) {
        let mut img = image::load_from_memory(bundled_bytes(model)).map_err(|e| format!("Built-in picture is damaged: {e}"))?.to_rgba8();
        if cutout {
            remove_solid_background(&mut img);
        }
        return Ok(img);
    }
    let path = display_path(p, cutout);
    image::open(&path).map(|i| i.to_rgba8()).map_err(|e| format!("Can't load {}: {e}", path.display()))
}

/// The elements worth marking on a picture of this model, in walkthrough order.
pub fn markable(model: PictureModel) -> Vec<Element> {
    use crate::model::{Btn, Side};
    let kind = model.kind();
    let mut v = vec![
        Element::Button(Btn::DUp),
        Element::Button(Btn::DDown),
        Element::Button(Btn::DLeft),
        Element::Button(Btn::DRight),
        Element::Button(Btn::Y),
        Element::Button(Btn::B),
        Element::Button(Btn::A),
        Element::Button(Btn::X),
        Element::Stick(Side::Left),
        Element::Stick(Side::Right),
        Element::Button(Btn::LB),
        Element::Button(Btn::RB),
        Element::Trigger(Side::Left),
        Element::Trigger(Side::Right),
        Element::Button(Btn::Back),
        Element::Button(Btn::Start),
        Element::Button(Btn::Guide),
    ];
    if kind.has_touchpad() {
        v.push(Element::Button(Btn::Touchpad));
    }
    if kind != ControllerKind::PlayStation4 {
        v.push(Element::Button(Btn::Misc1));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(img: &image::RgbaImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn keeps_the_original_and_makes_a_same_size_cutout() {
        // Dark background with a grey "controller" block and a darker panel inside it touching nothing.
        let mut img = image::RgbaImage::from_pixel(100, 60, image::Rgba([17, 17, 20, 255]));
        for y in 10..50 {
            for x in 20..80 {
                img.put_pixel(x, y, image::Rgba([42, 43, 48, 255]));
            }
        }
        for y in 20..40 {
            for x in 40..60 {
                img.put_pixel(x, y, image::Rgba([20, 21, 24, 255])); // close to the background, but enclosed
            }
        }
        let bytes = png(&img);
        let out = process(&bytes).unwrap();
        assert_eq!(out.raw.as_ref().map(|r| r.0.as_slice()), Some(bytes.as_slice()), "original bytes kept untouched");
        assert_eq!(out.original, img);
        let cut = out.cutout.expect("plain background gives a cutout");
        assert_eq!(cut.dimensions(), (100, 60), "same size, so button spots fit both");
        assert_eq!(cut.get_pixel(0, 0)[3], 0, "background is transparent");
        assert_eq!(cut.get_pixel(50, 30)[3], 255, "enclosed dark panel is kept");
        assert_eq!(cut.get_pixel(30, 20)[3], 255, "body is kept");
    }

    #[test]
    fn leaves_photos_alone() {
        let mut img = image::RgbaImage::new(64, 64);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = image::Rgba([(x * 4) as u8, (y * 4) as u8, 128, 255]);
        }
        let out = process(&png(&img)).unwrap();
        assert!(out.cutout.is_none(), "no plain background, no cutout");
    }

    #[test]
    fn the_whole_home_button_logo_lights_up() {
        // Two linked rings in different greys on a dark body, like the built-in home buttons.
        let mut img = image::RgbaImage::from_pixel(80, 60, image::Rgba([20, 21, 24, 255]));
        for y in 0..60u32 {
            for x in 0..80u32 {
                for (cx, grey) in [(32.0f32, 130u8), (48.0, 90)] {
                    let d = ((x as f32 - cx).powi(2) + (y as f32 - 30.0).powi(2)).sqrt();
                    if (7.0..=11.0).contains(&d) {
                        img.put_pixel(x, y, image::Rgba([grey, grey, grey, 255]));
                    }
                }
            }
        }
        let (x0, y0, bw, _bh, a) = logo_mask(&img, 40.0, 30.0, 20.0).unwrap();
        let at = |x: u32, y: u32| a[((y - y0) * bw + (x - x0)) as usize];
        assert_eq!(at(23, 30), 255, "left ring");
        assert_eq!(at(57, 30), 255, "right ring");
        assert_eq!(at(32, 30), 0, "the middle of a ring stays dark");
        assert_eq!(at(40, 12), 0, "the body stays dark");

        // The built-in pictures: both halves of the logo, and not the button around it.
        for model in PictureModel::ALL {
            let pic = bundled(model);
            let img = load_rgba(&pic, model, false).unwrap();
            let (w, h) = img.dimensions();
            let m = &pic.marks[&element_key(Element::Button(crate::model::Btn::Guide))];
            let (cx, r) = (m.x * w as f32, m.r * w as f32);
            let (x0, _y0, bw, _bh, a) = logo_mask(&img, cx, m.y * h as f32, r).unwrap_or_else(|| panic!("{model:?} has no logo"));
            let (mut left, mut right) = (0, 0);
            for (i, v) in a.iter().enumerate() {
                if *v == 255 {
                    if ((x0 + i as u32 % bw) as f32) < cx { left += 1 } else { right += 1 }
                }
            }
            let (lo, hi) = (left.min(right) as f32, left.max(right) as f32);
            assert!(lo > hi * 0.6, "{model:?}: both rings light, {left} and {right}");
            assert!(hi * 2.0 < std::f32::consts::PI * r * r * 0.8, "{model:?}: only the logo lights");
        }
    }

    #[test]
    fn mask_follows_the_button_and_fills_its_symbol() {
        // Grey body, a lighter round button of radius 10 at (30, 30) with a dark "symbol" in the middle.
        let mut img = image::RgbaImage::from_pixel(60, 60, image::Rgba([40, 40, 45, 255]));
        for y in 0..60u32 {
            for x in 0..60u32 {
                let d = ((x as f32 - 30.0).powi(2) + (y as f32 - 30.0).powi(2)).sqrt();
                if d <= 10.0 {
                    img.put_pixel(x, y, image::Rgba([90, 90, 98, 255]));
                }
                if d <= 3.0 {
                    img.put_pixel(x, y, image::Rgba([20, 20, 22, 255]));
                }
            }
        }
        // Marked a little off-centre and a little too big, as a user would.
        let (x0, y0, bw, _bh, a) = button_mask(&img, 31.0, 29.0, 12.0, false).unwrap();
        let at = |x: u32, y: u32| a[((y - y0) * bw + (x - x0)) as usize];
        assert_eq!(at(30, 30), 255, "symbol hole is filled");
        assert!(at(30, 22) > 0, "inside the button edge");
        assert_eq!(at(30, 18), 0, "outside the button stays dark");
        assert_eq!(at(42, 30), 0, "body next to the button stays dark");
    }

    #[test]
    fn wide_mask_covers_a_whole_touchpad() {
        // A 120 x 50 "touchpad" with dots, marked with a circle of radius 30 in its middle.
        let mut img = image::RgbaImage::from_pixel(200, 120, image::Rgba([40, 40, 45, 255]));
        for y in 35..85u32 {
            for x in 40..160u32 {
                let dot = x % 6 == 0 && y % 6 == 0;
                img.put_pixel(x, y, if dot { image::Rgba([60, 60, 66, 255]) } else { image::Rgba([25, 26, 30, 255]) });
            }
        }
        let (x0, y0, bw, _bh, a) = button_mask(&img, 100.0, 60.0, 30.0, true).unwrap();
        let at = |x: u32, y: u32| a[((y - y0) * bw + (x - x0)) as usize];
        assert!(at(42, 37) > 0 && at(157, 82) > 0, "corners lit");
        assert_eq!(at(100, 30), 0, "body above stays dark");
    }

    #[test]
    fn polygon_mask_fills_exactly_the_outline() {
        let (x0, y0, bw, _bh, a) = polygon_mask(&[[10.0, 10.0], [50.0, 10.0], [40.0, 30.0], [20.0, 30.0]], 64, 40).unwrap();
        let at = |x: u32, y: u32| a[((y - y0) * bw + (x - x0)) as usize];
        assert_eq!(at(30, 20), 255);
        assert_eq!(at(12, 28), 0, "outside the slanted side");
        assert_eq!((x0, y0), (10, 10));
    }

    #[test]
    fn every_model_has_a_built_in_picture_with_spots() {
        for m in PictureModel::ALL {
            let p = bundled(m);
            let img = load_rgba(&p, m, false).expect("decodes");
            assert!(img.width() > 600 && img.height() > 400);
            for e in markable(m) {
                assert!(p.marks.contains_key(&element_key(e)), "{} is missing {}", m.label(), element_key(e));
            }
            let cut = load_rgba(&p, m, true).unwrap();
            assert_eq!(cut.dimensions(), img.dimensions());
            assert_eq!(cut.get_pixel(0, 0)[3], 0, "overlay copy has no backdrop");
        }
    }

    #[test]
    fn rejects_non_images() {
        assert!(process(b"not an image").is_err());
    }

    #[test]
    fn every_model_has_marks_for_its_buttons() {
        assert!(markable(PictureModel::DualSense).contains(&Element::Button(crate::model::Btn::Touchpad)));
        assert!(!markable(PictureModel::Xbox).contains(&Element::Button(crate::model::Btn::Touchpad)));
        assert_eq!(PictureModel::from_kind(ControllerKind::PlayStation, true), PictureModel::DualSenseEdge);
        // Controllers Windows lists as Xbox ones are told apart by name.
        assert_eq!(PictureModel::named("8BitDo Ultimate 2C Wireless Controller"), Some(PictureModel::EightBitDo2C));
        assert_eq!(PictureModel::named("8BitDo Ultimate 2C (idle dongle)"), None);
        assert_eq!(PictureModel::named("GameSir Cyclone 2"), Some(PictureModel::GameSirCyclone2));
        assert_eq!(PictureModel::named("Xbox Wireless Controller"), None);
        assert_eq!(PictureModel::GameSirCyclone2.kind(), ControllerKind::Xbox);
    }
}
