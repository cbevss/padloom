//! Used by `build.rs` only: packs the pictures built into the app (see `pack.rs`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Packs every file of these folders of `assets`, each on its own.
pub fn folders(names: &[&str], to: &Path, level: i32) {
    let mut files: Vec<(PathBuf, PathBuf)> = Vec::new();
    for name in names {
        let from = Path::new("assets").join(name);
        println!("cargo:rerun-if-changed={}", from.display());
        std::fs::create_dir_all(to.join(name)).expect("create the folder for packed files");
        for file in std::fs::read_dir(&from).expect("read assets") {
            let path = file.expect("read assets").path();
            let packed = format!("{}.z", path.file_name().expect("file name").to_string_lossy());
            files.push((path, to.join(name).join(packed)));
        }
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()).min(8) {
            s.spawn(|| {
                while let Some((from, to)) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let whole = std::fs::read(from).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
                    let open = if from.extension().is_some_and(|e| e == "png") { loose(&whole).unwrap_or(whole) } else { whole };
                    std::fs::write(to, zstd::bulk::compress(&open, level).expect("pack")).expect("write packed file");
                }
            });
        }
    });
}

/// The same PNG with its pixels not squeezed yet, so that they can be packed better than PNG does.
fn loose(png: &[u8]) -> Option<Vec<u8>> {
    let (head, mut rest) = png.split_at_checked(8)?;
    let (mut before, mut squeezed, mut after) = (head.to_vec(), Vec::new(), Vec::new());
    while !rest.is_empty() {
        let size = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let (chunk, next) = rest.split_at_checked(size + 12)?;
        match &chunk[4..8] {
            b"IDAT" => squeezed.extend_from_slice(&chunk[8..8 + size]),
            _ if squeezed.is_empty() => before.extend_from_slice(chunk),
            _ => after.extend_from_slice(chunk),
        }
        rest = next;
    }
    let pixels = miniz_oxide::inflate::decompress_to_vec_zlib(&squeezed).ok()?;
    // The same stream, in blocks that say "as is", and the checksum it had.
    let mut stream = vec![0x78, 0x01];
    let blocks = pixels.chunks(0xFFFF);
    let last = blocks.len().checked_sub(1)?;
    for (i, block) in blocks.enumerate() {
        let size = block.len() as u16;
        stream.push((i == last) as u8);
        stream.extend(size.to_le_bytes());
        stream.extend((!size).to_le_bytes());
        stream.extend(block);
    }
    stream.extend(squeezed.last_chunk::<4>()?);
    let mut idat = b"IDAT".to_vec();
    idat.extend(&stream);
    before.extend((stream.len() as u32).to_be_bytes());
    before.extend(&idat);
    before.extend(crc32fast::hash(&idat).to_be_bytes());
    before.extend(after);
    Some(before)
}
