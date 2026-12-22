//! Profiles other people have shared: a list kept in Padloom's own GitHub repository, read only
//! when you ask for it. Each entry carries a share code, the same one-line text a friend could
//! paste to you. Nothing about you or this PC is sent to get the list.

use serde::{Deserialize, Serialize};
use std::io::Read;
use std::sync::Mutex;

const LIST: &str = "https://raw.githubusercontent.com/cbevss/padloom/main/gallery/index.json";
/// Where a profile is offered for the gallery: a new issue on Padloom's GitHub page.
const OFFER: &str = "https://github.com/cbevss/padloom/issues/new";

/// A shared profile.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Entry {
    pub name: String,
    /// The game it is for, or the kind of game.
    pub game: String,
    pub author: String,
    pub about: String,
    /// The profile itself, as a share code.
    pub code: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct List {
    pub version: u32,
    pub profiles: Vec<Entry>,
}

/// Where fetching the list has got to.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum State {
    #[default]
    NotAsked,
    Fetching,
    Got(Vec<Entry>),
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::NotAsked);

pub fn state() -> State {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Keeps a line of text from the list to a sane length and to one line.
fn line(text: &str, most: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(most).collect::<String>().trim().to_string()
}

/// The entries of a list's text that can be used: each must carry a share code that opens into
/// a profile Padloom can read. Words are cut to a sensible length, and a list is at most 300 long.
pub fn read(text: &str) -> Result<Vec<Entry>, String> {
    let list: List = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "The list of shared profiles could not be read.".to_string())?;
    if list.version > 1 {
        return Err("The list of shared profiles is for a newer Padloom. Update Padloom to see it.".into());
    }
    Ok(list
        .profiles
        .into_iter()
        .take(300)
        .filter(|e| crate::bundle::from_code(&e.code).is_some_and(|t| crate::bundle::parse(&t).is_ok()))
        .map(|e| Entry { name: line(&e.name, 60), game: line(&e.game, 60), author: line(&e.author, 40), about: line(&e.about, 240), code: e.code })
        .filter(|e| !e.name.is_empty())
        .collect())
}

/// Fetches the list, off the window's thread. `done` is called when it has arrived or failed.
pub fn fetch(done: impl FnOnce() + Send + 'static) {
    {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if *s == State::Fetching {
            return;
        }
        *s = State::Fetching;
    }
    let _ = std::thread::Builder::new().name("padloom-gallery".into()).spawn(move || {
        let got = (|| -> Result<Vec<Entry>, String> {
            let resp = crate::updater::agent()?.get(LIST).call().map_err(|e| match e {
                ureq::Error::Status(404, _) => "There are no shared profiles yet.".to_string(),
                e => format!("The list could not be fetched: {e}"),
            })?;
            // A list far bigger than any real one is not read.
            let mut text = String::new();
            resp.into_reader().take(4 << 20).read_to_string(&mut text).map_err(|e| format!("The list could not be fetched: {e}"))?;
            read(&text)
        })();
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = match got {
            Ok(list) => State::Got(list),
            Err(e) => State::Failed(e),
        };
        done();
    });
}

pub(crate) fn escape(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The link that opens a filled-in offer of a profile for the gallery. The share code goes in
/// the link when it is short enough for one; otherwise the offer asks for it to be pasted.
pub fn offer_url(profile: &str, code: &str) -> String {
    let code_part = if code.len() <= 5000 { code.to_string() } else { "(paste the share code here: it is on your clipboard)".to_string() };
    let body = format!("**Profile name:** {profile}\n**Game it is for:** \n**What it is like to play with:** \n**Name to credit:** \n\n**Share code:**\n```\n{code_part}\n```\n\nI made this profile and am happy for it to be listed in Padloom's gallery for anyone to use.");
    format!("{OFFER}?title={}&body={}", escape(&format!("Gallery: {profile}")), escape(&body))
}

/// The gallery's first entries: Padloom's own starter profiles, as the list's text.
pub fn seed(app_version: &str) -> String {
    use crate::games::{Kind, starter};
    let cfg = crate::model::Config::default();
    let none = crate::bundle::Include { macros: false, button_setup: false, auto_rules: false };
    let profiles = [Kind::Shooter, Kind::Action, Kind::Driving]
        .into_iter()
        .map(|kind| {
            let name = format!("{} starter", kind.label());
            let code = crate::bundle::to_code(&crate::bundle::export(&starter(kind, &name), &[], &cfg, none, app_version));
            Entry { name, game: format!("{} games", kind.label()), author: "Padloom".into(), about: kind.about().into(), code }
        })
        .collect();
    serde_json::to_string_pretty(&List { version: 1, profiles }).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seed_list_reads_back_as_three_profiles() {
        let list = read(&seed("1.0.0")).unwrap();
        assert_eq!(list.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Shooter starter", "Action starter", "Driving starter"]);
        let text = crate::bundle::from_code(&list[0].code).unwrap();
        assert_eq!(crate::bundle::parse(&text).unwrap().profile.name, "Shooter starter");
    }

    #[test]
    fn entries_that_are_not_profiles_are_left_out_and_words_are_kept_short() {
        let good = read(&seed("1.0.0")).unwrap().remove(0).code;
        let text = serde_json::json!({"version": 1, "profiles": [
            {"name": "No code", "code": ""},
            {"name": "Bad code", "code": "padloom:AAAA"},
            {"name": "", "code": good},
            {"name": format!("Long\n{}", "x".repeat(200)), "about": "y".repeat(900), "code": good},
        ]})
        .to_string();
        let list = read(&text).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].name.chars().count(), list[0].about.chars().count()), (60, 240));
        assert!(!list[0].name.contains('\n'));
        assert!(read("nonsense").is_err());
        assert!(read(r#"{"version": 2, "profiles": []}"#).is_err());
    }

    #[test]
    fn an_offer_link_is_filled_in_and_safe_to_open() {
        let url = offer_url("My R&D #1", "padloom:abc-_");
        assert!(url.starts_with("https://github.com/cbevss/padloom/issues/new?title=Gallery%3A%20My%20R%26D%20%231&body="));
        assert!(url.contains("padloom%3Aabc-_") && !url.contains(' ') && !url.contains('\n'));
        let long = offer_url("P", &format!("padloom:{}", "a".repeat(6000)));
        assert!(long.len() < 2000 && long.contains("paste%20the%20share%20code"));
    }
}
