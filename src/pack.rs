//! Pictures built into the app, packed tighter than PNG packs them, with nothing lost. `build.rs`
//! packs them while the app is built, and each one is unpacked when it is shown.
//!
//! Copies of Padloom up to 2.19.0 refuse an update over 64 MB, so what is built in has to stay
//! small for them to be able to update.

/// A file from `assets` as it is built in.
#[derive(Clone, Copy)]
pub struct Packed(pub &'static [u8]);

impl Packed {
    /// The file: a PNG, or a text.
    pub fn open(self) -> Vec<u8> {
        zstd::stream::decode_all(self.0).unwrap_or_default()
    }

    pub fn text(self) -> String {
        String::from_utf8(self.open()).unwrap_or_default()
    }
}

/// `packed!("mice/", "g502", ".png")` is `assets/mice/g502.png`.
macro_rules! packed {
    ($($part:expr),+) => {
        $crate::pack::Packed(include_bytes!(concat!(env!("OUT_DIR"), "/packed/", $($part),+, ".z")))
    };
}
pub(crate) use packed;

#[cfg(test)]
mod tests {
    /// What comes out is the picture that went in, to the last pixel.
    #[test]
    fn a_packed_file_is_the_same_file() {
        let pixels = |png: &[u8]| image::load_from_memory(png).unwrap();
        for (packed, png) in [
            (packed!("mice/g502.png"), &include_bytes!("../assets/mice/g502.png")[..]),
            (packed!("mice/g502.map.png"), &include_bytes!("../assets/mice/g502.map.png")[..]),
            (packed!("mice/g502.skin.png"), &include_bytes!("../assets/mice/g502.skin.png")[..]),
            (packed!("keyboards/wooting-60he.png"), &include_bytes!("../assets/keyboards/wooting-60he.png")[..]),
            (packed!("keyboards/wooting-60he.basic.png"), &include_bytes!("../assets/keyboards/wooting-60he.basic.png")[..]),
        ] {
            assert!(pixels(&packed.open()) == pixels(png));
        }
        assert_eq!(packed!("keyboards/wooting-60he.keys.json").text(), include_str!("../assets/keyboards/wooting-60he.keys.json"));
    }
}
