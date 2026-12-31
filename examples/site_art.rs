//! Makes the website's small copies of the Siege artwork: rank badges and operator icons.
//!
//!     cargo run --example site_art -- assets site/r6/art
//!
//! The site's own copies are smaller than the app's, so a page full of them loads quickly. Run
//! it again when a picture in `assets/ranks` or `assets/operators` changes or is added.

use image::imageops::FilterType;
use std::path::Path;

/// A folder of pictures, and the most dots across the site has any use for.
const SETS: [(&str, u32); 4] = [("operators", 80), ("ranks/legacy", 128), ("ranks/ranked-3", 128), ("ranks/legend", 128)];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = args.as_slice() else { panic!("give the assets folder and the folder to write to") };
    for (set, most) in SETS {
        let (from, to) = (Path::new(from).join(set), Path::new(to).join(set));
        std::fs::create_dir_all(&to).expect("the folder to write to");
        let mut bytes = 0;
        let mut count = 0;
        for file in std::fs::read_dir(&from).expect("the pictures") {
            let path = file.expect("a file").path();
            if path.extension().is_none_or(|e| e != "png") {
                continue;
            }
            let picture = image::open(&path).expect("a picture");
            let small = if picture.width().max(picture.height()) > most { picture.resize(most, most, FilterType::Lanczos3) } else { picture };
            let out = to.join(path.file_stem().expect("a name")).with_extension("webp");
            small.to_rgba8().save(&out).expect("the copy");
            bytes += std::fs::metadata(&out).map_or(0, |m| m.len());
            count += 1;
        }
        println!("{set}: {count} pictures, {} KB", bytes / 1024);
    }
}
