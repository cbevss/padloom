//! Makes the white gun pictures of the damage report out of Ubisoft's own.
//!
//!     cargo run --example gun_art -- FOLDER assets/guns
//!
//! The originals are the loadout pictures on the operators' pages of Ubisoft's Siege site, each
//! saved under its gun's name in small letters: `r4-c.png`, `spear-308.png`. They are outlines
//! filled with black; here all of it becomes white, and the clear edge around it goes. A new gun
//! also needs its line in `src/gun_art.rs`.

use image::{GrayAlphaImage, LumaA};
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = args.as_slice() else { panic!("give the folder of originals and the folder to write to") };
    std::fs::create_dir_all(to).expect("the folder to write to");
    let (mut count, mut bytes) = (0, 0);
    for file in std::fs::read_dir(from).expect("the originals") {
        let path = file.expect("a file").path();
        let picture = image::open(&path).expect("a picture").to_rgba8();
        let there: Vec<(u32, u32)> = picture.enumerate_pixels().filter(|p| p.2.0[3] > 8).map(|p| (p.0, p.1)).collect();
        let (left, right) = (there.iter().map(|p| p.0).min().expect("something on it"), there.iter().map(|p| p.0).max().unwrap());
        let (top, bottom) = (there.iter().map(|p| p.1).min().unwrap(), there.iter().map(|p| p.1).max().unwrap());
        let white = GrayAlphaImage::from_fn(right - left + 1, bottom - top + 1, |x, y| LumaA([255, picture.get_pixel(left + x, top + y).0[3]]));
        let out = Path::new(to).join(path.file_name().expect("a name"));
        white.save(&out).expect("the white one");
        bytes += std::fs::metadata(&out).map_or(0, |m| m.len());
        count += 1;
    }
    println!("{count} pictures, {} KB", bytes / 1024);
}
