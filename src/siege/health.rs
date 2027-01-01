//! What is going on in the part of Padloom that belongs to Siege, as a list of plain facts: for
//! whoever wants to know why something doesn't show, and to copy into a question about it.
//! Nothing in it says who anybody is. What is gathered is held to that once more before it is
//! shown, so that a text from elsewhere can't bring a name in with it.

use super::cfg::{Cfg, Nine, STARTERS, Which};
use super::beside;
use super::show::{Phase, Up};
use super::spot::{self, Screen};
use super::table;
use crate::lang::{meant, tr};
use std::time::Duration;

/// One thing and how it is.
#[derive(Clone, PartialEq, Debug)]
pub struct Fact {
    pub name: String,
    pub value: String,
    /// Something is wrong with it.
    pub bad: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub head: &'static str,
    pub facts: Vec<Fact>,
}

/// Where the damage of the rounds that are held came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Source {
    #[default]
    Nothing,
    Replays,
    Log,
}

/// Everything the list is made from, as it was at one moment.
#[derive(Clone, Default)]
pub struct Seen {
    pub version: String,
    pub windows: String,
    pub running: bool,
    pub front: bool,
    pub minimised: bool,
    pub source: Source,
    /// How long ago Siege saved its last round, and whether it takes one down right now.
    pub saved: Option<Duration>,
    pub recording: bool,
    /// How stats.cc is, where it is installed.
    pub beside: Option<beside::State>,
    pub phase: Phase,
    pub up: Up,
    /// Rounds the report holds, and whether you and the match are known in the last of them.
    pub rounds: usize,
    pub you: bool,
    pub of_match: bool,
    /// Whether a profile was chosen as one's own, and whether somebody is signed in.
    pub claimed: bool,
    pub signed_in: bool,
    pub screens: Vec<Screen>,
    /// The one everything is shown on.
    pub screen: Screen,
    pub answers: crate::tracker::Sum,
    pub pictures: usize,
    pub here: usize,
    /// Names, ids and the like that must be nowhere in the list.
    pub private: Vec<String>,
}

/// Looks at everything there is to know. `private` is what the caller knows to be somebody's.
pub fn look(c: &Cfg, private: Vec<String>) -> Seen {
    let rounds = crate::fights::rounds();
    let last = rounds.last();
    let mut private = private;
    private.extend(["USERNAME", "COMPUTERNAME"].iter().filter_map(|v| std::env::var(v).ok()));
    private.extend(rounds.iter().flat_map(|r| r.players.iter().flat_map(|p| [p.id.clone(), p.name.clone()]).chain([r.id.clone()])));
    private.extend(c.app.searched.iter().cloned().chain([c.app.last.clone()]));
    let source = match last {
        _ if crate::hitlog::live() => Source::Log,
        Some(r) if r.exact => Source::Log,
        Some(_) => Source::Replays,
        None => Source::Nothing,
    };
    let folder = crate::replay::folder(false);
    let file = |f: fn(&std::path::Path) -> Option<std::time::SystemTime>| folder.as_deref().and_then(f).map(|t| t.elapsed().unwrap_or_default());
    Seen {
        version: crate::updater::current_version().to_string(),
        windows: crate::platform::windows_name(),
        running: crate::replay::running().is_some(),
        front: crate::fights::siege_in_front(),
        minimised: spot::minimised(),
        source,
        saved: file(crate::replay::last_saved),
        recording: file(crate::replay::recording).is_some_and(|t| t < super::show::LONGEST),
        beside: beside::state(c, crate::replay::running().is_some()),
        phase: super::show::phase(),
        up: super::show::up(),
        rounds: rounds.len(),
        you: last.is_some_and(|r| r.me().is_some()),
        of_match: last.is_some_and(|r| !r.id.is_empty()),
        claimed: false,
        signed_in: crate::account::look().account.is_some(),
        screens: spot::screens(),
        screen: spot::screen(c),
        answers: crate::tracker::all_kept(),
        pictures: super::kit::pictures(),
        here: super::here::now().len(),
        private,
    }
}

/// A screen as people call it: Windows says "\\.\DISPLAY2".
pub fn screen_name(name: &str) -> String {
    let number: String = name.chars().skip_while(|c| !c.is_ascii_digit()).filter(char::is_ascii_digit).collect();
    if number.is_empty() { tr("Display").to_string() } else { tf!("Display {}", number) }
}

fn yes(v: bool) -> String {
    if v { meant("Yes", "Yes, as an answer") } else { meant("No", "No, as an answer") }.to_string()
}

fn phase_name(p: Phase) -> &'static str {
    match p {
        Phase::Nothing => tr("No match is on, or it isn't known"),
        Phase::Picks => tr("Choosing operators"),
        Phase::Prep => tr("Preparation"),
        Phase::Action => tr("Action"),
        Phase::Between => tr("Between rounds"),
        Phase::Over => tr("The match is over"),
    }
}

fn since(d: Duration) -> String {
    match d.as_secs() {
        s @ 0..90 => tf!("{} s ago", s),
        s => tf!("{} min ago", s / 60),
    }
}

/// The facts in groups, with nothing private left in any of them.
pub fn groups(c: &Cfg, s: &Seen) -> Vec<Group> {
    let mut all: Vec<Group> = Vec::new();
    let mut group = |head: &'static str, facts: Vec<(&str, String, bool)>| {
        let facts = facts.into_iter().map(|(name, value, bad)| Fact { name: tr(name).to_string(), value: clean(&value, &s.private), bad }).collect();
        all.push(Group { head, facts });
    };
    let set = if STARTERS.contains(&c.active.as_str()) { tr(STARTERS.iter().find(|n| **n == c.active).unwrap_or(&STARTERS[0])).to_string() } else { tr("One of your own").to_string() };
    group("Padloom", vec![("Version", s.version.clone(), false), ("Windows", s.windows.clone(), false), ("Settings version", c.version.to_string(), false), ("Settings in use", set, false), ("Show Padloom over Siege", yes(c.general.on), !c.general.on)]);
    let source = match s.source {
        Source::Nothing => tr("No round has been seen yet"),
        Source::Replays => tr("Siege's own replays"),
        Source::Log => tr("A live log on this PC"),
    };
    let beside = s.beside.map(|b| {
        let value = if b == beside::State::Refused { tr("It couldn't be opened").to_string() } else { yes(b == beside::State::Runs) };
        ("stats.cc is running", value, matches!(b, beside::State::Missing | beside::State::Refused))
    });
    group(
        "Rainbow Six Siege",
        [
            ("Running", yes(s.running), false),
            ("In front", yes(s.front), false),
            ("Minimised", yes(s.minimised), false),
            ("Rounds come from", source.to_string(), false),
            ("Last round Siege saved", s.saved.map_or_else(|| tr("Siege keeps no match replays yet").to_string(), since), s.saved.is_none()),
            ("Siege is recording a round", yes(s.recording), false),
            ("What is on right now", phase_name(s.phase).to_string(), false),
            ("Rounds held", s.rounds.to_string(), false),
            ("Your player is known", if s.rounds > 0 { yes(s.you) } else { "–".into() }, s.rounds > 0 && !s.you),
            ("The match is known", if s.rounds > 0 { yes(s.of_match) } else { "–".into() }, s.rounds > 0 && !s.of_match),
        ]
        .into_iter()
        .chain(beside)
        .collect(),
    );
    let gone = !c.general.monitor.is_empty() && s.screens.iter().all(|w| w.name != c.general.monitor);
    let chosen = match c.general.monitor.as_str() {
        "" => tr("The game's own").to_string(),
        m if gone => tf!("{} (not connected)", screen_name(m)),
        m => screen_name(m),
    };
    let mut screens: Vec<(&str, String, bool)> = vec![("Monitor chosen", chosen, gone), ("Shown on", screen_name(&s.screen.name), false)];
    let sizes: Vec<String> = s.screens.iter().map(|w| tf!("{}: {} by {}, panels at {} %", screen_name(&w.name), w.wide(), w.high(), (spot::unit(c, w) * 100.0).round())).collect();
    screens.push(("Monitors", if sizes.is_empty() { "–".into() } else { sizes.join("\n") }, sizes.is_empty()));
    group("Monitors", screens);

    let places = spot::spots(&c.place, &s.screen);
    let stands = |which: Which| {
        let p = spot::of(&places, which);
        let at = tr(Nine::NAMES[p.at.place()]);
        if p.at == Nine::Custom { format!("{at}, {:.0} % / {:.0} %", p.free[0] * 100.0, p.free[1] * 100.0) } else if p.x != 0.0 || p.y != 0.0 { format!("{at}, {:+.0} / {:+.0} px", p.x, p.y) } else { at.to_string() }
    };
    let is_up: Vec<&str> = [(s.up.report, "Damage report"), (s.up.board, "Scoreboard"), (s.up.app, "Application overlay"), (s.up.editor, "Arranging the panels"), (s.up.defuser, "Defuser warning")].iter().filter(|u| u.0).map(|u| tr(u.1)).collect();
    group(
        "Panels",
        vec![
            ("On screen right now", if is_up.is_empty() { tr("Nothing").to_string() } else { is_up.join(", ") }, false),
            ("Damage report", stands(Which::Report), !c.report.on),
            ("Scoreboard", stands(Which::Board), !c.board.on),
            ("Application overlay", stands(Which::App), !c.app.on),
            ("Turned off", [(c.report.on, "Damage report"), (c.board.on, "Scoreboard"), (c.app.on, "Application overlay"), (c.defuser.on, "Defuser warning")].iter().filter(|o| !o.0).map(|o| tr(o.1)).collect::<Vec<_>>().join(", "), false),
        ]
        .into_iter()
        .filter(|f| !f.1.is_empty())
        .map(|(n, v, _)| (n, v, false))
        .collect(),
    );
    let clashes = table::clashes(c);
    let told = if clashes.is_empty() { tr("None").to_string() } else { clashes.iter().map(|(a, b, k)| format!("{k}: {} / {}", tr(a), tr(b))).collect::<Vec<_>>().join("\n") };
    group("Hotkeys", vec![("Keys used twice", told, !clashes.is_empty())]);
    let a = &s.answers;
    group(
        "Look-ups",
        vec![
            ("Answers held", a.answers.to_string(), false),
            ("Being looked up", a.asking.to_string(), false),
            ("Failed", a.failed.to_string(), a.failed > 0),
            ("Last answer", a.last.map_or("–".into(), since), false),
            ("Last problem", a.problem.clone().map_or_else(|| tr("None").to_string(), |p| tr(&p).to_string()), a.problem.is_some()),
            ("Pictures held", s.pictures.to_string(), false),
        ],
    );
    group("You", vec![("Your Siege profile is chosen", yes(s.claimed), false), ("Signed in", yes(s.signed_in), false), ("Players around you using Padloom", s.here.to_string(), false)]);
    all
}

/// The list as text to copy.
pub fn words(groups: &[Group]) -> String {
    groups.iter().map(|g| format!("{}\n{}", tr(g.head), g.facts.iter().map(|f| format!("  {}: {}", f.name, f.value.replace('\n', "; "))).collect::<Vec<_>>().join("\n"))).collect::<Vec<_>>().join("\n\n")
}

/// A text without anything that could say who somebody is: the names and ids given, and
/// whatever looks like a folder, an address, a long id or a key.
fn clean(text: &str, private: &[String]) -> String {
    let mut out = text.to_string();
    let mut names: Vec<&str> = private.iter().map(|p| p.trim()).filter(|p| p.chars().count() >= 3).collect();
    // The longest first, so that no half of one is left.
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in names {
        out = without(&out, n);
    }
    out.split_inclusive(char::is_whitespace)
        .map(|w| {
            let word = w.trim_end();
            if tells(word) { w.replacen(word, HIDDEN, 1) } else { w.to_string() }
        })
        .collect()
}

const HIDDEN: &str = "[…]";

/// Every place of a name taken out, however it is written.
fn without(text: &str, name: &str) -> String {
    let (low, name) = (text.to_lowercase(), name.to_lowercase());
    // Some letters are longer written small: then nothing lines up, and all of it goes.
    if low.len() != text.len() {
        return if low.contains(&name) { HIDDEN.to_string() } else { text.to_string() };
    }
    let (mut out, mut from) = (String::new(), 0);
    while let Some(at) = low[from..].find(&name) {
        out.push_str(&text[from..from + at]);
        out.push_str(HIDDEN);
        from += at + name.len();
    }
    out + &text[from..]
}

/// Whether a word is a folder, an address, an id or a key.
fn tells(word: &str) -> bool {
    let long = word.trim_matches(|c: char| !c.is_alphanumeric());
    let letters = long.chars().filter(|c| c.is_ascii_alphanumeric()).count();
    let digits = long.chars().filter(char::is_ascii_digit).count();
    word.contains(":\\") || word.contains(":/") || word.starts_with("\\\\") || word.contains('@') || (letters >= 16 && digits >= 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen() -> Seen {
        let screen = Screen { name: "\\\\.\\DISPLAY2".into(), area: [0, 0, 2560, 1440], main: true };
        Seen {
            version: "2.18.0".into(),
            windows: "Windows 11 (build 26300)".into(),
            running: true,
            source: Source::Log,
            saved: Some(Duration::from_secs(40)),
            rounds: 3,
            you: true,
            screens: vec![Screen { name: "\\\\.\\DISPLAY1".into(), area: [0, 0, 1920, 1080], main: false }, screen.clone()],
            screen,
            answers: crate::tracker::Sum { answers: 12, failed: 1, asking: 0, last: Some(Duration::from_secs(200)), problem: Some("Nordwind (4f1c2a90-77aa-4b1e-9c55-0123456789ab) wasn't found in C:\\Users\\Nordwind\\AppData".into()) },
            private: vec!["Nordwind".into(), "4f1c2a90-77aa-4b1e-9c55-0123456789ab".into(), "ab".into()],
            ..Default::default()
        }
    }

    #[test]
    fn nothing_in_the_list_says_who_anybody_is() {
        crate::lang::set(crate::lang::Lang::English);
        let mut c = Cfg::default();
        // Even a set somebody named after themselves.
        c.add("Nordwind's own");
        c.app.searched = vec!["Birch".into()];
        let text = words(&groups(&c, &seen()));
        for no in ["nordwind", "4f1c2a90", "0123456789ab", "\\", "appdata", "users", "birch"] {
            assert!(!text.to_lowercase().contains(no), "{no} is in\n{text}");
        }
        for yes in ["2.18.0", "Windows 11 (build 26300)", "A live log on this PC", "One of your own", "Display 2", "2560", "Rounds held: 3", "wasn't found"] {
            assert!(text.contains(yes), "{yes} isn't in\n{text}");
        }
    }

    #[test]
    fn a_word_that_tells_is_taken_out_and_others_are_left() {
        for told in ["C:\\Users\\Rook1", "\\\\pc\\share", "https://padloom.app/api", "rook1@example.com", "eyJhbGciOiJIUzI1NiIsInR5cCI6", "0f8fad5b-d9cd-469f-a165-70867728950e"] {
            assert!(tells(told), "{told}");
        }
        for fine in ["2560", "Windows", "(build", "Preparation", "100", "2.18.0", "Application", "–"] {
            assert!(!tells(fine), "{fine}");
        }
        assert_eq!(clean("Rook1 and ROOK1, not Rook", &["Rook1".into()]), "[…] and […], not Rook");
    }

    #[test]
    fn what_is_wrong_stands_out() {
        crate::lang::set(crate::lang::Lang::English);
        let mut c = Cfg::default();
        let bad = |c: &Cfg, s: &Seen| groups(c, s).iter().flat_map(|g| g.facts.clone()).filter(|f| f.bad).map(|f| f.name).collect::<Vec<_>>();
        let mut s = seen();
        (s.answers.failed, s.answers.problem, s.of_match) = (0, None, true);
        assert!(bad(&c, &s).is_empty(), "{:?}", bad(&c, &s));
        c.keys.live = c.keys.app.clone();
        c.general.monitor = "\\\\.\\DISPLAY7".into();
        (s.you, s.answers.failed, s.saved, s.beside) = (false, 2, None, Some(beside::State::Missing));
        assert_eq!(bad(&c, &s), ["Last round Siege saved", "Your player is known", "stats.cc is running", "Monitor chosen", "Keys used twice", "Failed"]);
        for (b, said) in [(beside::State::Runs, "stats.cc is running: Yes"), (beside::State::Off, "stats.cc is running: No"), (beside::State::Refused, "It couldn't be opened")] {
            s.beside = Some(b);
            assert!(words(&groups(&c, &s)).contains(said), "{said}");
            assert_eq!(bad(&c, &s).contains(&"stats.cc is running".to_string()), b == beside::State::Refused);
        }
        s.beside = None;
        assert!(!words(&groups(&c, &s)).contains("stats.cc"));
    }

    #[test]
    fn it_can_be_gathered_without_a_game() {
        let c = Cfg::default();
        let all = groups(&c, &look(&c, vec!["Nordwind".into()]));
        assert!(all.len() >= 7 && all.iter().all(|g| !g.facts.is_empty() && g.facts.iter().all(|f| !f.value.is_empty())));
    }
}
