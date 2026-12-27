//! A few words Padloom leaves at the end of a clip it recorded: what each of its sound tracks
//! holds, and a number of its own to find what was recorded beside it by. They stay with the
//! file when it is renamed or moved, and other players skip them.

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// What a sound track holds.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Voice {
    /// All the PC played, voice chat with it. It comes first, since players play the first track.
    All,
    Mic,
    /// What the PC played but for Discord.
    Rest,
    Discord,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Tag {
    pub id: String,
    pub sounds: Vec<Voice>,
}

/// What marks the words as Padloom's among the parts of an MP4 file.
const OURS: [u8; 16] = *b"Padloom clip tag";
/// The most a tag is ever read: they are a line long.
const MOST: u64 = 64 * 1024;

/// Puts the tag at the end of a finished video.
pub fn write(path: &Path, tag: &Tag) -> std::io::Result<()> {
    let words = serde_json::to_vec(tag)?;
    let mut part = Vec::with_capacity(words.len() + 24);
    part.extend(((words.len() + 24) as u32).to_be_bytes());
    part.extend(b"uuid");
    part.extend(OURS);
    part.extend(words);
    File::options().append(true).open(path)?.write_all(&part)
}

/// Finds a video's tag, going from one part of the file to the next.
pub fn read(path: &Path) -> Option<Tag> {
    let mut f = File::open(path).ok()?;
    let all = f.metadata().ok()?.len();
    let mut at = 0u64;
    // A file has a handful of parts; one that seems to have thousands isn't one of ours.
    for _ in 0..4096 {
        if at + 8 > all {
            return None;
        }
        f.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 8];
        f.read_exact(&mut head).ok()?;
        let mut size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as u64;
        let mut begun = 8;
        if size == 1 {
            let mut long = [0u8; 8];
            f.read_exact(&mut long).ok()?;
            (size, begun) = (u64::from_be_bytes(long), 16);
        }
        // Nothing: it goes on to the end of the file, with no part after it.
        if size < begun || at.checked_add(size)? > all {
            return None;
        }
        if &head[4..] == b"uuid" && (begun + 16..MOST).contains(&size) {
            let mut inside = vec![0u8; (size - begun) as usize];
            f.read_exact(&mut inside).ok()?;
            if let Some(words) = inside.strip_prefix(&OURS) {
                return serde_json::from_slice(words).ok();
            }
        }
        at += size;
    }
    None
}

/// A number no other clip has.
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    // Each of these begins from a random place of Windows' choosing.
    let random = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", random(), random())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_is_found_again_and_other_files_have_none() {
        let path = std::env::temp_dir().join(format!("padloom-tag-{}.mp4", std::process::id()));
        let part = |name: &[u8; 4], inside: &[u8]| [&((inside.len() + 8) as u32).to_be_bytes()[..], name, inside].concat();
        // One part with its size written the long way, as big ones have it.
        let long = [&1u32.to_be_bytes()[..], b"mdat", &21u64.to_be_bytes(), b"12345"].concat();
        std::fs::write(&path, [part(b"ftyp", b"isom"), long, part(b"uuid", b"somebody else's words"), part(b"moov", &[7; 40])].concat()).unwrap();
        assert_eq!(read(&path), None);
        let tag = Tag { id: new_id(), sounds: vec![Voice::All, Voice::Mic, Voice::Rest, Voice::Discord] };
        write(&path, &tag).unwrap();
        assert_eq!(read(&path), Some(tag));
        // A file cut short, one with nonsense in it, and none at all.
        std::fs::write(&path, [part(b"ftyp", b"isom"), vec![0, 0, 9, 9, b'm', b'd', b'a', b't', 1]].concat()).unwrap();
        assert_eq!(read(&path), None);
        std::fs::write(&path, [0u8; 64]).unwrap();
        assert_eq!(read(&path), None);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read(&path), None);
        assert!(new_id() != new_id() && new_id().len() == 32);
    }
}
