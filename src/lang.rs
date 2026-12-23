//! The app's languages. The app is written in English; every other language is a list of the
//! same texts translated, looked up by the English text as it is shown. A text with no
//! translation is shown in English.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    /// Whatever Windows is set to, where Padloom has it; English otherwise.
    #[default]
    System,
    English,
    Spanish,
    Portuguese,
    French,
    German,
    Russian,
    Chinese,
    Japanese,
    Korean,
}

impl Lang {
    pub const ALL: [Lang; 10] = [Lang::System, Lang::English, Lang::Spanish, Lang::Portuguese, Lang::French, Lang::German, Lang::Russian, Lang::Chinese, Lang::Japanese, Lang::Korean];

    /// A language's name, in that language, so it can be found by someone who reads no other.
    pub fn name(self) -> &'static str {
        match self {
            Lang::System => "Same as Windows",
            Lang::English => "English",
            Lang::Spanish => "Español",
            Lang::Portuguese => "Português (Brasil)",
            Lang::French => "Français",
            Lang::German => "Deutsch",
            Lang::Russian => "Русский",
            Lang::Chinese => "简体中文",
            Lang::Japanese => "日本語",
            Lang::Korean => "한국어",
        }
    }

    /// The short name its file of translations goes by.
    fn code(self) -> &'static str {
        match self {
            Lang::System | Lang::English => "en",
            Lang::Spanish => "es",
            Lang::Portuguese => "pt",
            Lang::French => "fr",
            Lang::German => "de",
            Lang::Russian => "ru",
            Lang::Chinese => "zh",
            Lang::Japanese => "ja",
            Lang::Korean => "ko",
        }
    }

    fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL.into_iter().skip(1).find(|l| l.code() == code)
    }

    /// The language Windows shows its own menus in, if Padloom has it.
    fn of_windows() -> Lang {
        // The low ten bits of Windows' language number say which language, whatever the country.
        match unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF {
            0x0A => Lang::Spanish,
            0x16 => Lang::Portuguese,
            0x0C => Lang::French,
            0x07 => Lang::German,
            0x19 => Lang::Russian,
            0x04 => Lang::Chinese,
            0x11 => Lang::Japanese,
            0x12 => Lang::Korean,
            _ => Lang::English,
        }
    }

    /// The fonts in Windows that have this language's letters, best first, where Padloom's
    /// own font doesn't: a file in the Fonts folder, which font in the file, and how big and
    /// how much lower to draw it so it sits level with Padloom's own font (fonts measure their
    /// letters differently).
    pub fn fonts(self) -> &'static [(&'static str, u32, f32, f32)] {
        match self {
            Lang::Chinese => &[("msyh.ttc", 0, 1.0, 0.0), ("simsun.ttc", 0, 1.0, 0.0)],
            Lang::Japanese => &[("meiryo.ttc", 0, 0.9, 0.25), ("YuGothM.ttc", 0, 0.9, 0.25), ("msgothic.ttc", 0, 0.9, 0.0)],
            Lang::Korean => &[("malgun.ttf", 0, 1.0, 0.0)],
            _ => &[],
        }
    }
}

/// The language in use, as a place in `Lang::ALL`. Never `System`: that is worked out first.
static NOW: AtomicU8 = AtomicU8::new(1);
/// Dev aid: every text that goes through here is shown between marks, so a text that doesn't
/// (and so can never be translated) stands out in a snapshot.
static MARK: AtomicU8 = AtomicU8::new(0);

/// Sets the language to show. `PADLOOM_LANG` (a short name such as "de", or "mark") overrides
/// it, for snapshots.
pub fn set(lang: Lang) {
    static FORCED: OnceLock<Option<Lang>> = OnceLock::new();
    let forced = FORCED.get_or_init(|| {
        let asked = std::env::var("PADLOOM_LANG").ok()?;
        if asked == "mark" {
            MARK.store(1, Ordering::Relaxed);
        }
        Lang::from_code(&asked)
    });
    let lang = forced.unwrap_or(lang);
    let lang = if lang == Lang::System { Lang::of_windows() } else { lang };
    NOW.store(Lang::ALL.iter().position(|l| *l == lang).unwrap_or(1) as u8, Ordering::Relaxed);
}

/// The language being shown.
pub fn now() -> Lang {
    Lang::ALL[NOW.load(Ordering::Relaxed) as usize % Lang::ALL.len()]
}

type Table = HashMap<&'static str, &'static str>;

/// One language's texts by their English, read the first time the language is shown.
fn table(lang: Lang) -> Option<&'static Table> {
    static TABLES: [OnceLock<Table>; 10] = [const { OnceLock::new() }; 10];
    let text = texts(lang)?;
    let at = Lang::ALL.iter().position(|l| *l == lang)?;
    Some(TABLES[at].get_or_init(|| read(include_str!("../lang/keys.json"), text)))
}

/// A language's list of texts, as it is built into the app.
fn texts(lang: Lang) -> Option<&'static str> {
    Some(match lang {
        Lang::System | Lang::English => return None,
        Lang::Spanish => include_str!("../lang/es.json"),
        Lang::Portuguese => include_str!("../lang/pt.json"),
        Lang::French => include_str!("../lang/fr.json"),
        Lang::German => include_str!("../lang/de.json"),
        Lang::Russian => include_str!("../lang/ru.json"),
        Lang::Chinese => include_str!("../lang/zh.json"),
        Lang::Japanese => include_str!("../lang/ja.json"),
        Lang::Korean => include_str!("../lang/ko.json"),
    })
}

/// Pairs the English texts with one language's, which are two lists in the same order. A text
/// left empty has no translation.
fn read(keys: &str, texts: &str) -> Table {
    let keys: Vec<String> = serde_json::from_str(keys).unwrap_or_default();
    let texts: Vec<String> = serde_json::from_str(texts).unwrap_or_default();
    // Read once and kept for as long as the app runs.
    keys.into_iter().zip(texts).filter(|(k, t)| !t.is_empty() && k != t).map(|(k, t)| (&*k.leak(), &*t.leak())).collect()
}

fn marked(text: &str) -> &'static str {
    // Dev aid only: the marked texts are kept for good, which a snapshot can afford.
    static MADE: std::sync::Mutex<Option<HashMap<String, &'static str>>> = std::sync::Mutex::new(None);
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    made.get_or_insert_with(HashMap::new).entry(text.to_string()).or_insert_with(|| format!("\u{2039}{text}\u{203A}").leak())
}

/// A text in the language being shown, or as it is where there is no translation.
pub fn tr(text: &str) -> &str {
    if MARK.load(Ordering::Relaxed) == 1 && !text.is_empty() && !text.starts_with('\u{2039}') {
        return marked(text);
    }
    table(now()).and_then(|t| t.get(text).copied()).unwrap_or(text)
}

/// A text whose English is one word with several meanings: a home page and the Home key, a
/// player's level and a level surface. English shows the word; the other languages go by the
/// fuller text, which says which one is meant.
pub fn meant(word: &'static str, fuller: &'static str) -> &'static str {
    if now() == Lang::English { word } else { tr(fuller) }
}

/// A text made from a pattern with values in it ("Saved {} clips"), in the language being
/// shown. It is given the pattern and the finished English; the values are read back out of
/// the English and put into the translated pattern, which may hold them in another order.
/// Whenever that can't be done for certain, the English is what is shown.
pub fn tf(pattern: &'static str, english: String) -> String {
    if MARK.load(Ordering::Relaxed) == 1 {
        return marked(&english).to_string();
    }
    let Some(to) = table(now()).and_then(|t| t.get(pattern).copied()) else { return english };
    fill(pattern, &english, to).unwrap_or(english)
}

/// A pattern as the texts between its values, and what each value's braces hold.
fn parts(pattern: &str) -> (Vec<String>, Vec<String>) {
    let (mut texts, mut values) = (vec![String::new()], Vec::new());
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                texts.last_mut().unwrap().push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                texts.last_mut().unwrap().push('}');
            }
            '{' => {
                values.push(chars.by_ref().take_while(|c| *c != '}').collect());
                texts.push(String::new());
            }
            c => texts.last_mut().unwrap().push(c),
        }
    }
    (texts, values)
}

fn fill(pattern: &str, english: &str, to: &str) -> Option<String> {
    let (texts, names) = parts(pattern);
    // Read each value out of the English: it lies between the texts either side of it.
    let mut rest = english.strip_prefix(texts[0].as_str())?;
    let mut values = Vec::with_capacity(names.len());
    for (i, after) in texts.iter().enumerate().skip(1) {
        let end = if i == texts.len() - 1 {
            rest.len().checked_sub(after.len()).filter(|_| rest.ends_with(after.as_str()))?
        } else if after.is_empty() {
            // Two values with nothing between them: where one ends can't be told.
            return None;
        } else {
            rest.find(after.as_str())?
        };
        values.push(&rest[..end]);
        rest = &rest[end + after.len()..];
    }
    let (texts, wanted) = parts(to);
    let mut used = vec![false; names.len()];
    let mut out = texts[0].clone();
    for (want, after) in wanted.iter().zip(&texts[1..]) {
        // A value is named as it is in the English; the first of that name not yet used.
        // A bare number names a value by its place.
        let at = (0..names.len()).find(|i| !used[*i] && names[*i] == *want).or_else(|| want.parse::<usize>().ok().filter(|n| *n < names.len()))?;
        used[at] = true;
        out.push_str(values[at]);
        out.push_str(after);
    }
    Some(out)
}

/// A text with values in it, in the language being shown. Written like `format!`.
#[macro_export]
macro_rules! tf {
    ($pattern:literal $($rest:tt)*) => {
        $crate::lang::tf($pattern, format!($pattern $($rest)*))
    };
}

/// The link that opens a new issue on Padloom's GitHub page for a better translation, with the
/// language and version already written in. Nothing is sent until the person submits it there.
pub fn suggest_url(lang: Lang) -> String {
    let lang = if lang == Lang::System { Lang::of_windows() } else { lang };
    let title = format!("Translation: {}", lang.name());
    let body = format!("Language: {} ({})\nPadloom version: {}\n\nWhere in the app (which tab, and what it says now):\n\n\nWhat it should say:\n\n", lang.name(), lang.code(), env!("CARGO_PKG_VERSION"));
    format!("https://github.com/cbevss/padloom/issues/new?title={}&body={}", crate::gallery::escape(&title), crate::gallery::escape(&body))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_translation_suggestion_names_its_language() {
        let url = super::suggest_url(super::Lang::German);
        assert!(url.starts_with("https://github.com/cbevss/padloom/issues/new?title=Translation%3A%20Deutsch&body=Language%3A%20Deutsch%20%28de%29"), "{url}");
        assert!(!url.contains(' ') && !url.contains('\n'));
    }

    use super::*;

    #[test]
    fn values_move_to_where_the_translation_wants_them() {
        let fill = |p, e, t| fill(p, e, t);
        assert_eq!(fill("Saved {} of {total:.0} clips", "Saved 3 of 12 clips", "{total:.0} Clips, {} gespeichert").as_deref(), Some("12 Clips, 3 gespeichert"));
        // The same name twice is taken in order; a number names a value by its place.
        assert_eq!(fill("{} to {}", "0:01 to 0:09", "von {} bis {}").as_deref(), Some("von 0:01 bis 0:09"));
        assert_eq!(fill("{} to {}", "0:01 to 0:09", "{1} <- {0}").as_deref(), Some("0:09 <- 0:01"));
        // A value may be left out, and braces written twice are plain braces.
        assert_eq!(fill("{n} clip{s}", "2 clips", "{n} Clips").as_deref(), Some("2 Clips"));
        assert_eq!(fill("{{{}}}", "{7}", "<{}>").as_deref(), Some("<7>"));
        // A value at either end, and one that is empty.
        assert_eq!(fill("{} is on", "Pad is on", "An: {}").as_deref(), Some("An: Pad"));
        assert_eq!(fill("clip{s}, done", "clip, done", "[{s}]").as_deref(), Some("[]"));
    }

    #[test]
    fn what_cannot_be_read_back_stays_english() {
        // Two values touching, a translation asking for a value there isn't, English that
        // isn't from the pattern.
        assert_eq!(fill("{}{} left", "12 left", "{} {}"), None);
        assert_eq!(fill("{} left", "3 left", "{count} übrig"), None);
        assert_eq!(fill("{} left", "nothing", "{} übrig"), None);
    }

    #[test]
    fn texts_pair_up_by_place_and_empty_ones_are_skipped() {
        let t = read(r#"["On","Off","Padloom"]"#, r#"["An","","Padloom"]"#);
        assert_eq!(t.get("On"), Some(&"An"));
        assert_eq!((t.get("Off"), t.get("Padloom")), (None, None));
        // A broken file means English, not a crash.
        assert!(read("[", "nonsense").is_empty());
    }

    #[test]
    fn every_language_has_a_text_for_each_english_one() {
        let keys: Vec<String> = serde_json::from_str(include_str!("../lang/keys.json")).unwrap();
        for lang in Lang::ALL.into_iter().skip(2) {
            let all: Vec<String> = serde_json::from_str(texts(lang).unwrap()).unwrap();
            assert_eq!(all.len(), keys.len(), "{lang:?}'s list is not the length of the English one");
            let n = all.iter().filter(|t| !t.is_empty()).count();
            assert!(n * 100 >= keys.len() * 97, "{lang:?} has {n} of {} texts", keys.len());
        }
    }

    #[test]
    fn translations_keep_the_values_of_their_patterns() {
        let keys: Vec<String> = serde_json::from_str(include_str!("../lang/keys.json")).unwrap();
        for lang in Lang::ALL.into_iter().skip(2) {
            let Some(t) = table(lang) else { continue };
            for key in keys.iter().filter(|k| k.contains('{')) {
                let Some(to) = t.get(key.as_str()) else { continue };
                let (_, names) = parts(key);
                let (_, wanted) = parts(to);
                let mut left = names.clone();
                for w in &wanted {
                    let at = left.iter().position(|n| n == w);
                    assert!(at.is_some() || w.parse::<usize>().is_ok_and(|n| n < names.len()), "{lang:?}: {to:?} asks for {{{w}}}, which {key:?} doesn't have");
                    if let Some(at) = at {
                        left.remove(at);
                    }
                }
            }
        }
    }
}
