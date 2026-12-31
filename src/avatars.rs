//! Players' profile pictures, from Ubisoft's own picture server.
//!
//! stats.cc gives each player's Ubisoft id, and Ubisoft shows anyone the picture that goes with
//! it. A picture is asked for once while the app is open, a few at a time, and kept in memory.
//! The pictures of people signed in to Padloom come from Discord's in the same way.

use eframe::egui::{self, ColorImage, TextureHandle};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Bigger than any picture this size is; more is not read.
const MOST: u64 = 600 * 1024;
/// How many are asked for at once, and how many are kept.
const AT_ONCE: usize = 4;
const KEPT: usize = 240;

enum Slot {
    Asking,
    Have(Arc<image::RgbaImage>, Instant),
    /// It couldn't be had; tried again after a while.
    Failed(Instant),
}

static SLOTS: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);

/// Whether this is an id Ubisoft gives: it goes into an address, so nothing else may.
pub fn is_id(id: &str) -> bool {
    id.len() == 36 && id.char_indices().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// A picture's file as dots. Only an ordinary small picture is taken.
fn read(bytes: &[u8]) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(1024), Some(1024), Some(16 << 20));
    reader.limits(limits);
    let picture = reader.decode().ok()?.to_rgba8();
    (picture.width() >= 16 && picture.height() >= 16).then_some(picture)
}

/// A picture softened until only its colours are left, for behind a player's name: a band across
/// its middle, `wide` times as wide as it is high.
fn soften(picture: &image::RgbaImage, wide: f32) -> image::RgbaImage {
    use image::imageops::{blur, crop_imm, resize, FilterType};
    let (w, h) = picture.dimensions();
    let band = ((w as f32 / wide) as u32).clamp(4, h);
    let small = resize(&crop_imm(picture, 0, (h - band) / 2, w, band).to_image(), 64, 24, FilterType::Triangle);
    resize(&blur(&small, 2.2), 512, 192, FilterType::CatmullRom)
}

/// A player's picture softened into a backdrop, once the picture is in.
pub fn backdrop(ctx: &egui::Context, id: &str, wide: f32) -> Option<TextureHandle> {
    if !is_id(id) {
        return None;
    }
    let id = id.to_ascii_lowercase();
    let key = egui::Id::new(("avatar-backdrop", &id));
    if let Some(made) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return Some(made);
    }
    let soft = soften(&*picture(ctx, &id)?, wide);
    let made = ctx.load_texture("avatar-backdrop", ColorImage::from_rgba_unmultiplied([soft.width() as usize, soft.height() as usize], &soft), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, made.clone()));
    Some(made)
}

/// What a Discord picture goes by here: whose it is and which one.
fn of_discord(account: &str, picture: &str) -> Option<String> {
    let digits = (5..=24).contains(&account.len()) && account.bytes().all(|b| b.is_ascii_digit());
    let named = (1..=64).contains(&picture.len()) && picture.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    (digits && named).then(|| format!("discord/{account}/{picture}"))
}

fn fetch(id: &str) -> Option<image::RgbaImage> {
    // Dev aid: with saved answers in place of the internet, a saved picture stands for everyone's.
    if let Some(dir) = std::env::var_os("PADLOOM_TRACKER_FILES") {
        let dir = std::path::Path::new(&dir);
        return std::fs::read(dir.join(format!("avatar-{id}.png"))).or_else(|_| std::fs::read(dir.join("avatar.png"))).ok().and_then(|b| read(&b));
    }
    use std::io::Read;
    let from = match id.strip_prefix("discord/") {
        Some(whose) => format!("https://cdn.discordapp.com/avatars/{whose}.png?size=128"),
        None => format!("https://ubisoft-avatars.akamaized.net/{id}/default_146_146.png"),
    };
    let answer = crate::tracker::site_agent().ok()?.get(&from).call().ok()?;
    let mut bytes = Vec::new();
    answer.into_reader().take(MOST).read_to_end(&mut bytes).ok()?;
    read(&bytes)
}

/// A player's picture at a size, by their Ubisoft id. None until it is in, or if there is none;
/// the window is drawn again when it arrives.
pub fn get(ctx: &egui::Context, id: &str, size: f32) -> Option<TextureHandle> {
    if !is_id(id) {
        return None;
    }
    sized(ctx, id.to_ascii_lowercase(), size)
}

/// The picture of someone signed in to Padloom, in the same way.
pub fn discord(ctx: &egui::Context, account: &str, picture: &str, size: f32) -> Option<TextureHandle> {
    sized(ctx, of_discord(account, picture)?, size)
}

fn sized(ctx: &egui::Context, id: String, size: f32) -> Option<TextureHandle> {
    let px = ((size * ctx.pixels_per_point()).round() as u32).clamp(8, 512);
    let key = egui::Id::new(("avatar", &id, px));
    if let Some(made) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return Some(made);
    }
    let picture = picture(ctx, &id)?;
    // Brought down to the dots it fills, so it stays sharp when small.
    let fitted = image::imageops::resize(&*picture, px, px, image::imageops::FilterType::Triangle);
    let made = ctx.load_texture(format!("avatar-{px}"), ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &fitted), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, made.clone()));
    Some(made)
}

/// A player's picture as dots of so many a side, for a panel that isn't drawn by egui. `came` is
/// called when it wasn't there yet and is in.
pub fn art(id: &str, side: u32, came: fn()) -> Option<Arc<crate::toast::Art>> {
    /// Those brought down to a size: a panel is drawn again whenever anything on it changes.
    static FITTED: Mutex<Option<HashMap<(String, u32), Arc<crate::toast::Art>>>> = Mutex::new(None);
    if !is_id(id) {
        return None;
    }
    let key = (id.to_ascii_lowercase(), side);
    if let Some(made) = FITTED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|f| f.get(&key)) {
        return Some(made.clone());
    }
    let picture = picture_for(&key.0, came)?;
    let fitted = image::imageops::resize(&*picture, side, side, image::imageops::FilterType::Triangle);
    let mut dots = fitted.into_raw();
    dots.chunks_exact_mut(4).for_each(|d| (0..3).for_each(|k| d[k] = (d[k] as u32 * d[3] as u32 / 255) as u8));
    let made = Arc::new(crate::toast::Art { side, dots });
    let mut guard = FITTED.lock().unwrap_or_else(|e| e.into_inner());
    let fitted = guard.get_or_insert_with(HashMap::new);
    if fitted.len() >= KEPT {
        fitted.clear();
    }
    fitted.insert(key, made.clone());
    Some(made)
}

fn picture(ctx: &egui::Context, id: &str) -> Option<Arc<image::RgbaImage>> {
    let ctx = ctx.clone();
    picture_for(id, move || crate::ui::wake(&ctx))
}

fn picture_for(id: &str, came: impl FnOnce() + Send + 'static) -> Option<Arc<image::RgbaImage>> {
    let mut guard = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    let slots = guard.get_or_insert_with(HashMap::new);
    match slots.get_mut(id) {
        Some(Slot::Have(p, used)) => {
            *used = Instant::now();
            return Some(p.clone());
        }
        Some(Slot::Asking) => return None,
        Some(Slot::Failed(at)) if at.elapsed() < Duration::from_secs(120) => return None,
        _ => {}
    }
    // Dev aid: a snapshot is one picture, so it waits.
    if std::env::var_os("PADLOOM_SNAPSHOT_TRACKER").is_some() {
        let got = fetch(id).map(Arc::new);
        slots.insert(id.to_string(), got.clone().map_or(Slot::Failed(Instant::now()), |p| Slot::Have(p, Instant::now())));
        return got;
    }
    if slots.values().filter(|s| matches!(s, Slot::Asking)).count() >= AT_ONCE {
        // Its turn comes when one of those is in.
        return None;
    }
    if slots.len() >= KEPT {
        let oldest = slots.iter().filter_map(|(k, s)| if let Slot::Have(_, used) = s { Some((*used, k.clone())) } else { None }).min();
        if let Some((_, k)) = oldest {
            slots.remove(&k);
        }
    }
    slots.insert(id.to_string(), Slot::Asking);
    let id = id.to_string();
    let started = std::thread::Builder::new().name("padloom-picture".into()).spawn({
        let id = id.clone();
        move || {
            let got = fetch(&id);
            let slot = got.map_or(Slot::Failed(Instant::now()), |p| Slot::Have(Arc::new(p), Instant::now()));
            SLOTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(id, slot);
            came();
        }
    });
    if started.is_err() {
        slots.insert(id, Slot::Failed(Instant::now()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_id_goes_into_an_address() {
        assert!(is_id("0c8784d1-2fb7-4b5b-bad1-ea6d51b1800b"));
        for bad in ["", "0c8784d1", "0c8784d1-2fb7-4b5b-bad1-ea6d51b1800/", "../../../../../../../../../../../../x", "0c8784d12fb74b5bbad1ea6d51b1800b0000"] {
            assert!(!is_id(bad), "{bad}");
        }
    }

    #[test]
    fn a_discord_picture_goes_by_whose_it_is() {
        assert_eq!(of_discord("111111111111111111", "a_1f2e3d").as_deref(), Some("discord/111111111111111111/a_1f2e3d"));
        for (account, picture) in [("", "a"), ("111111111111111111", ""), ("11111x", "a"), ("111111", "../x"), ("111111", "a?b"), ("111111", "a/b")] {
            assert_eq!(of_discord(account, picture), None);
        }
    }

    #[test]
    fn a_picture_is_brought_down_to_a_size_once() {
        let id = "00000001-0000-4000-8000-0000000000aa";
        let picture = Arc::new(image::RgbaImage::from_pixel(146, 146, image::Rgba([200, 100, 40, 255])));
        SLOTS.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.into(), Slot::Have(picture, Instant::now()));
        let small = art(id, 34, || {}).unwrap();
        assert_eq!((small.side, &small.dots[..4], small.dots.len()), (34, &[200, 100, 40, 255][..], 34 * 34 * 4));
        assert!(Arc::ptr_eq(&small, &art(&id.to_uppercase(), 34, || {}).unwrap()));
        assert_eq!(art(id, 45, || {}).unwrap().side, 45);
        assert!(art("nobody", 34, || {}).is_none());
    }

    #[test]
    fn a_picture_is_read_and_anything_else_is_not() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(146, 146, image::Rgba([200, 150, 40, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert_eq!(read(&png).map(|p| p.dimensions()), Some((146, 146)));
        assert!(read(b"<html>not a picture</html>").is_none());
        let mut huge = Vec::new();
        image::GrayImage::new(3000, 20).write_to(&mut std::io::Cursor::new(&mut huge), image::ImageFormat::Png).unwrap();
        assert!(read(&huge).is_none());
    }
}
