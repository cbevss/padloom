//! What Padloom remembers about clips beside the videos themselves: which are starred, which
//! game each is from, the moments that mattered in it, and an edit that isn't finished. It is
//! kept in one small file with Padloom's settings, by the clips' file names.

use super::edit::Edit;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A moment worth finding again.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Mark {
    pub at: i64,
    /// Your side scored. Otherwise the clip key was pressed.
    pub score: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct About {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub star: bool,
    /// The game, once the clip's name no longer says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit: Option<Edit>,
}

struct Book {
    /// Where it is kept; None keeps it in memory only.
    file: Option<PathBuf>,
    clips: BTreeMap<String, About>,
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

impl Book {
    fn open(file: Option<PathBuf>) -> Self {
        let clips = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { file, clips }
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Ok(data) = serde_json::to_vec(&self.clips) {
            let _ = crate::storage::write_atomic(file, &data);
        }
    }

    fn change(&mut self, name: String, change: impl FnOnce(&mut About)) {
        let mut about = self.clips.get(&name).cloned().unwrap_or_default();
        change(&mut about);
        if about == About::default() {
            if self.clips.remove(&name).is_some() {
                self.save();
            }
        } else if self.clips.get(&name) != Some(&about) {
            self.clips.insert(name, about);
            self.save();
        }
    }
}

fn with<T>(f: impl FnOnce(&mut Book) -> T) -> T {
    let mut book = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    f(book.get_or_insert_with(|| Book::open(Some(crate::storage::root().join("clips.json")))))
}

/// Keeps nothing on disk from here on and starts empty: for pictures of the app and for tests.
pub fn only_in_memory() {
    let mut book = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    if book.as_ref().is_none_or(|b| b.file.is_some()) {
        *book = Some(Book::open(None));
    }
}

/// Whether nothing is to be kept on disk.
pub fn in_memory() -> bool {
    BOOK.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|b| b.file.is_none())
}

fn name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn about(path: &Path) -> About {
    with(|b| b.clips.get(&name(path)).cloned().unwrap_or_default())
}

pub fn change(path: &Path, f: impl FnOnce(&mut About)) {
    with(|b| b.change(name(path), f));
}

/// A clip was given another name.
pub fn moved(from: &Path, to: &Path) {
    with(|b| {
        let about = b.clips.remove(&name(from));
        let mut changed = about.is_some();
        b.clips.extend(about.map(|a| (name(to), a)));
        // Edits that use the clip find it under its new name.
        for c in b.clips.values_mut().filter_map(|a| a.edit.as_mut()).flat_map(|e| e.clips.iter_mut()).filter(|c| c.path == from) {
            c.path = to.to_path_buf();
            changed = true;
        }
        if changed {
            b.save();
        }
    });
}

/// The game and the time a clip's file name was made of, as in
/// "Rocket League 2026-12-22 21.04.33 recording".
pub fn split_name(name: &str) -> Option<(&str, &str)> {
    let digits = |s: &str, like: &str| s.len() == like.len() && s.bytes().zip(like.bytes()).all(|(a, b)| if b == b'0' { a.is_ascii_digit() } else { a == b });
    (1..name.len()).filter(|i| name.is_char_boundary(*i) && name.as_bytes()[i - 1] == b' ').find_map(|i| {
        let when = name.get(i..i + 19)?;
        digits(when, "0000-00-00 00.00.00").then(|| (name[..i].trim_end(), when))
    })
}

/// The game a clip is from, where that is known.
pub fn game_of(path: &Path, about: &About) -> Option<String> {
    about.game.clone().or_else(|| {
        let stem = path.file_stem()?.to_string_lossy().into_owned();
        split_name(&stem).map(|(game, _)| game.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clips_name_says_its_game_and_time() {
        assert_eq!(split_name("Rocket League 2026-12-22 21.04.33"), Some(("Rocket League", "2026-12-22 21.04.33")));
        assert_eq!(split_name("Tom Clancy's Rainbow Six Siege 2026-12-22 21.04.33 recording"), Some(("Tom Clancy's Rainbow Six Siege", "2026-12-22 21.04.33")));
        assert_eq!(split_name("ポケモン 2026-12-22 21.04.33 cut"), Some(("ポケモン", "2026-12-22 21.04.33")));
        assert_eq!(split_name("my best goal"), None);
        assert_eq!(split_name("2026-12-22 21.04.33"), None);
    }

    #[test]
    fn what_is_remembered_is_there_the_next_time() {
        let file = super::super::save::tests::scratch("clips.json");
        let clip = "Rocket League 2026-12-22 21.04.33.mp4";
        let mut b = Book::open(Some(file.clone()));
        b.change(clip.into(), |a| a.star = true);
        let mut edit = Edit::new("a.mp4".into(), 100_000_000, (1920, 1080));
        edit.split(super::super::edit::Spot { clip: 0, at: 30_000_000 });
        b.change(clip.into(), |a| {
            a.edit = Some(edit.clone());
            a.marks = vec![Mark { at: 5, score: true }];
        });
        let mut b = Book::open(Some(file.clone()));
        let a = b.clips.get(clip).cloned().unwrap();
        assert!(a.star && a.edit == Some(edit) && a.marks.len() == 1);
        // Nothing left to remember: it is forgotten.
        b.change(clip.into(), |a| *a = About::default());
        assert!(Book::open(Some(file.clone())).clips.is_empty());
        // A broken file starts afresh rather than stopping anything.
        std::fs::write(&file, b"{not json").unwrap();
        assert!(Book::open(Some(file)).clips.is_empty());
    }
}
