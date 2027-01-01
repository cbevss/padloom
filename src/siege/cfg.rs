//! The settings of everything Padloom shows over Siege. Each is written down once, with what it
//! is to begin with; `table` says how each is called and shown on the settings page.

use crate::scripts::{HotInput, Hotkey};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// A group of settings: each with its kind and what it is to begin with.
macro_rules! group {
    ($(#[$m:meta])* $name:ident { $($(#[$f:meta])* $field:ident: $t:ty = $first:expr,)* }) => {
        $(#[$m])*
        #[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
        #[serde(default)]
        pub struct $name { $($(#[$f])* pub $field: $t,)* }
        impl Default for $name {
            fn default() -> Self { Self { $($field: $first,)* } }
        }
    };
}

/// One of several, each with its name. The first is what it is to begin with.
macro_rules! choice {
    ($(#[$m:meta])* $name:ident { $first:ident = $said:expr, $($more:ident = $text:expr,)* }) => {
        $(#[$m])*
        #[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
        pub enum $name { #[default] $first, $($more,)* }
        impl $name {
            pub const ALL: &'static [$name] = &[$name::$first, $($name::$more,)*];
            pub const NAMES: &'static [&'static str] = &[$said, $($text,)*];
            pub fn place(self) -> usize { Self::ALL.iter().position(|a| *a == self).unwrap_or(0) }
            #[allow(dead_code)] // Not every one of them is chosen from a list.
            pub fn at(n: usize) -> Self { Self::ALL.get(n).copied().unwrap_or_default() }
        }
    };
}

pub type Rgb = [u8; 3];

group!(
    /// All of them.
    Cfg {
        /// Which make of these settings a file was written by.
        version: u32 = VERSION,
        /// What an older Padloom had elsewhere has been brought over.
        moved: bool = false,
        /// The saved set of settings in use, and all there are.
        active: String = "Default".into(),
        saved: Vec<Saved> = Vec::new(),
        general: General = General::default(),
        report: Report = Report::default(),
        detail: Detail = Detail::default(),
        board: Board = Board::default(),
        columns: Columns = Columns::default(),
        app: App = App::default(),
        live: Live = Live::default(),
        rounds: Rounds = Rounds::default(),
        people: People = People::default(),
        presence: Presence = Presence::default(),
        looks: Looks = Looks::default(),
        place: Place = Place::default(),
        keys: Keys = Keys::default(),
        touch: Touch = Touch::default(),
        hide: Hide = Hide::default(),
        notes: Notes = Notes::default(),
        defuser: Defuser = Defuser::default(),
        speed: Speed = Speed::default(),
    }
);

pub const VERSION: u32 = 1;

group!(
    General {
        on: bool = true,
        only_siege: bool = true,
        hide_minimised: bool = true,
        hide_menu: bool = false,
        spectating: bool = true,
        /// The screen everything is shown on, by Windows' name for it; empty is the game's own.
        monitor: String = String::new(),
        remember_spots: bool = true,
        restore: bool = true,
        /// Opens stats.cc with Siege, where it is installed.
        stats_app: bool = true,
        tips: bool = true,
    }
);

choice!(
    /// The three pages of the damage report.
    View { Fights = "Your Fights", Lobby = "Whole Lobby", Round = "Round", }
);
choice!(Hides { Prep = "When the next round begins", Picks = "When operators are chosen", Action = "When the action phase begins", Never = "Only when I close it", });
choice!(Sort { Order = "As they happened", Newest = "Newest first", Most = "Most damage first", });
choice!(Opens { Nothing = "None", Newest = "The most recent", Fatal = "The one that killed you", });

group!(
    Report {
        on: bool = true,
        at_end: bool = true,
        after_death: bool = false,
        after_match: bool = true,
        make_way: bool = true,
        hides: Hides = Hides::Prep,
        timer: bool = false,
        stay: f32 = 20.0,
        delay: f32 = 0.0,
        pause_hover: bool = true,
        pause_pin: bool = true,
        hide_for_board: bool = true,
        back_after_board: bool = true,
        hide_for_app: bool = true,
        back_after_app: bool = true,
        latest: bool = true,
        view: View = View::Fights,
        remember_view: bool = false,
        sort: Sort = Sort::Order,
        opens: Opens = Opens::Nothing,
        empty: bool = true,
        friendly: bool = true,
        own: bool = true,
        gadgets: bool = true,
        blasts: bool = true,
        surroundings: bool = true,
        downs: bool = true,
        assists: bool = true,
        trades: bool = true,
        kills: bool = true,
        deaths: bool = true,
        headshots: bool = true,
        left: bool = true,
        times: bool = true,
    }
);

choice!(By { Team = "By team", Player = "By player", });
choice!(Side { Auto = "Wherever there is room", Left = "On the left", Right = "On the right", });

group!(
    Detail {
        expand: bool = true,
        op_icons: bool = true,
        op_names: bool = true,
        gun_icons: bool = true,
        gun_names: bool = true,
        names: bool = true,
        values: bool = true,
        counts: bool = true,
        bodies: bool = true,
        limb_damage: bool = true,
        limb_counts: bool = true,
        body_tips: bool = true,
        fatal: bool = true,
        shade: bool = false,
        out: bool = true,
        into: bool = true,
        far: bool = true,
        rooms: bool = true,
        floors: bool = true,
        first: bool = true,
        reply: bool = true,
        length: bool = true,
        trades: bool = true,
        graph: bool = true,
        marks: bool = true,
        rings: bool = true,
        graph_times: bool = true,
        graph_tips: bool = true,
        timeline: bool = true,
        lobby: bool = true,
        lobby_bodies: bool = true,
        lobby_sums: bool = true,
        lobby_fights: bool = true,
        lobby_graphs: bool = true,
        lobby_by: By = By::Team,
        side: Side = Side::Auto,
        wide: f32 = 364.0,
        scale: f32 = 1.0,
        body_size: f32 = 1.0,
        graph_high: f32 = 1.0,
        most: f32 = 9.0,
        compact: bool = false,
    }
);

choice!(BoardTab { Career = "Career", Play = "Scoreboard", });
choice!(Native { Over = "Cover it completely", Placed = "Leave both as they are", });
choice!(
    /// Which playlist's numbers the careers are of.
    Playlist { Match = "The match's own", Flex = "Ranked Flex", Solo = "Ranked Solo/Duo", Legend = "Legend Division", Unranked = "Unranked", Quick = "Quick Match", All = "All playlists", }
);
choice!(HistorySort { Most = "Most rounds first", Order = "As they were played", Name = "By name", });

group!(
    Board {
        on: bool = true,
        native: Native = Native::Over,
        tab: BoardTab = BoardTab::Career,
        remember_tab: bool = true,
        playlist: Playlist = Playlist::Match,
        in_picks: bool = false,
        in_prep: bool = false,
        at_end: bool = false,
        after_death: bool = false,
        at_match_end: bool = false,
        hide_action: bool = false,
        stay: f32 = 8.0,
        esc: bool = true,
        /// Whether it stays for the pointer's sake once its key is let go of. It did unless told
        /// otherwise, under another name, up to 2.20.
        stay_touched: bool = false,
        refresh: bool = true,
        sort: Option<Col> = None,
        sort_up: bool = false,
        remember_sort: bool = false,
        sorting: bool = true,
        freeze: bool = true,
        you_top: bool = false,
        you_lit: bool = true,
        /// A red cross over whoever is dead, and their name in red.
        fallen: bool = true,
        party_lit: bool = false,
        party: bool = true,
        slots: bool = true,
        avatars: bool = true,
        ops: bool = true,
        met: bool = true,
        details: bool = true,
        tips: bool = true,
        review: bool = true,
        history: bool = true,
        history_atk: bool = true,
        history_def: bool = true,
        history_counts: bool = true,
        history_live: bool = true,
        history_mark: bool = true,
        history_sort: HistorySort = HistorySort::Most,
        history_ms: f32 = 120.0,
        history_scale: f32 = 1.0,
        history_pin: bool = true,
        bans: bool = true,
        averages: bool = true,
        scores: bool = true,
        sides: bool = true,
        away: bool = true,
        number: bool = true,
        map: bool = true,
        mode: bool = true,
        kind: bool = true,
        match_id: bool = true,
        footer: bool = true,
        hints: bool = true,
        ping_colours: bool = true,
        ping_high: f32 = 100.0,
        best: bool = false,
        leading: bool = false,
        compact: bool = false,
    }
);

choice!(
    /// Everything a column of the scoreboard can be.
    Col {
        Name = "Player name", Flex = "Ranked Flex", Solo = "Ranked Solo/Duo", Level = "Level", Matches = "Matches", Wr = "Win rate", Kd = "KD", Kpm = "Kills per match", Hs = "Headshot percentage",
        Atk = "Attack operators", Def = "Defence operators", Max2 = "Highest Ranked 2.0", Max3 = "Highest Ranked 3.0", Rank = "Current rank", Max = "Highest rank ever", Score = "Score", Kda = "K / D / A", Kills = "Kills", Deaths = "Deaths", Assists = "Assists",
        Entries = "Entries", Opened = "Opening kills", Fell = "Opening deaths", EntryDiff = "Entry differential", Kpr = "Kills per round", Dpr = "Damage per round", Srv = "Survival percentage", Clutch = "Clutches",
        Ping = "Ping", Dealt = "Total damage", Taken = "Damage received", Heads = "Headshots", PlayHs = "Match headshot percentage", PlayKd = "Match KD", Apr = "Assists per round", Dea = "Deaths per round", Trades = "Trades", Survived = "Rounds survived",
    }
);

/// A column: whether it is there, and how wide in the board's own measure.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Column {
    pub what: Col,
    pub on: bool,
    pub wide: f32,
}

const fn column(what: Col, on: bool, wide: f32) -> Column {
    Column { what, on, wide }
}

/// The columns of the careers as they are to begin with.
pub const CAREER: [Column; 12] = [
    column(Col::Name, true, 206.0),
    column(Col::Flex, true, 68.0),
    column(Col::Solo, true, 93.0),
    column(Col::Level, true, 63.0),
    column(Col::Matches, true, 80.0),
    column(Col::Wr, true, 53.0),
    column(Col::Kd, true, 51.0),
    column(Col::Kpm, true, 52.0),
    column(Col::Hs, true, 58.0),
    column(Col::Atk, true, 95.0),
    column(Col::Def, true, 92.0),
    column(Col::Max2, true, 74.0),
];
pub const CAREER_LAST: [Column; 2] = [column(Col::Max3, true, 69.0), column(Col::Max, false, 76.0)];

/// The columns of the match, the ones to begin with first.
pub const PLAY: [Column; 27] = [
    column(Col::Name, true, 336.0),
    column(Col::Score, true, 68.0),
    column(Col::Kda, true, 101.0),
    column(Col::Kills, false, 50.0),
    column(Col::Deaths, false, 50.0),
    column(Col::Assists, false, 50.0),
    column(Col::Entries, true, 111.0),
    column(Col::Opened, false, 60.0),
    column(Col::Fell, false, 60.0),
    column(Col::EntryDiff, false, 56.0),
    column(Col::Kpr, true, 57.0),
    column(Col::Dpr, true, 55.0),
    column(Col::Srv, true, 58.0),
    column(Col::Clutch, true, 54.0),
    column(Col::PlayKd, false, 54.0),
    column(Col::Dealt, false, 64.0),
    column(Col::Taken, false, 64.0),
    column(Col::Heads, false, 54.0),
    column(Col::PlayHs, false, 58.0),
    column(Col::Trades, false, 58.0),
    column(Col::Apr, false, 54.0),
    column(Col::Dea, false, 60.0),
    column(Col::Rank, true, 68.0),
    column(Col::Max, true, 72.0),
    column(Col::Max2, false, 74.0),
    column(Col::Max3, false, 69.0),
    column(Col::Ping, true, 74.0),
];

fn career_columns() -> Vec<Column> {
    CAREER.into_iter().chain(CAREER_LAST).collect()
}

group!(
    Columns {
        career: Vec<Column> = career_columns(),
        play: Vec<Column> = PLAY.to_vec(),
        fit: bool = true,
        kda_one: bool = true,
        entries_one: bool = true,
    }
);

impl Columns {
    /// The shorter and the longer make of both lists.
    pub fn compact() -> Self {
        let mut c = Self::default();
        let keep = |list: &mut Vec<Column>, on: &[Col]| list.iter_mut().for_each(|c| c.on = on.contains(&c.what));
        keep(&mut c.career, &[Col::Name, Col::Flex, Col::Solo, Col::Wr, Col::Kd, Col::Max]);
        keep(&mut c.play, &[Col::Name, Col::Score, Col::Kda, Col::Dpr, Col::Rank, Col::Max, Col::Ping]);
        c
    }

    pub fn detailed() -> Self {
        let mut c = Self::default();
        let more = [Col::PlayKd, Col::Dealt, Col::Taken, Col::PlayHs, Col::Trades];
        c.play.iter_mut().for_each(|c| c.on |= more.contains(&c.what));
        c.play[0].wide = 250.0;
        c
    }

    /// Nothing twice or missing, the player first, and nothing too thin to be read.
    fn check(&mut self) {
        for (list, all) in [(&mut self.career, career_columns()), (&mut self.play, PLAY.to_vec())] {
            let mut seen: Vec<Col> = Vec::new();
            list.retain(|c| {
                let good = all.iter().any(|a| a.what == c.what) && !seen.contains(&c.what);
                seen.push(c.what);
                good
            });
            for a in &all {
                if list.iter().any(|c| c.what == a.what) {
                    continue;
                }
                // The rank of the season is younger than most columns written down: it comes in
                // beside the highest one, and shows where that does.
                match list.iter().position(|c| a.what == Col::Rank && c.what == Col::Max) {
                    Some(n) => list.insert(n, Column { on: list[n].on, ..*a }),
                    None => list.push(Column { on: false, ..*a }),
                }
            }
            list.iter_mut().for_each(|c| c.wide = limit(c.wide, 36.0, 420.0, 60.0));
            let name = list.iter().position(|c| c.what == Col::Name).unwrap_or(0);
            let mut first = list.remove(name);
            (first.on, first.wide) = (true, first.wide.max(150.0));
            list.insert(0, first);
        }
    }
}

choice!(
    /// The pages the tracker over the game can open on.
    Page { Home = "Home", Boards = "Leaderboards", Mine = "My Profile", Live = "Live Match", Settings = "Settings", }
);
choice!(
    /// How far back statistics go.
    Range { Usual = "What suits each page", Season = "This season", Day = "Past 24 hours", Week = "Past 7 days", Fortnight = "Past 14 days", Month = "Past 30 days", All = "All time", }
);
choice!(Platform { Pc = "PC", PlayStation = "PlayStation", Xbox = "Xbox", });
choice!(BoardKind { Flex = "Ranked Flex", Solo = "Ranked Solo/Duo", Legend = "Legend Division", });
choice!(
    /// Whose players a leaderboard is of. stats.cc has none of one console alone.
    BoardOf { Pc = "PC", Console = "Consoles", All = "Every platform", }
);
choice!(ProfileTab { Overview = "Overview", Matches = "Matches", Seasons = "Seasons", Encounters = "Encounters", Operators = "Operators", Maps = "Maps", });

impl Platform {
    pub fn slug(self) -> &'static str {
        ["pc", "playstation", "xbox"][self.place()]
    }
}

group!(
    App {
        on: bool = true,
        page: Page = Page::Home,
        live_first: bool = true,
        last_page: bool = false,
        home_idle: bool = false,
        keep_profile: bool = true,
        keep_filters: bool = true,
        keep_scroll: bool = true,
        keep_history: bool = true,
        keep_size: bool = true,
        keep_spot: bool = true,
        lock_spot: bool = false,
        lock_size: bool = false,
        wide: f32 = 1420.0,
        high: f32 = 875.0,
        dim: bool = false,
        dim_by: f32 = 0.4,
        esc: bool = true,
        outside: bool = false,
        unfocused: bool = true,
        action: bool = false,
        search: bool = true,
        recents: bool = true,
        recents_most: f32 = 8.0,
        version: bool = true,
        status: bool = true,
        bell: bool = true,
        account: bool = true,
        discord: bool = true,
        support: bool = true,
        refresh: bool = true,
        nav: bool = true,
        page_motion: bool = true,
        chart_motion: bool = true,
        boards: BoardKind = BoardKind::Flex,
        boards_platform: BoardOf = BoardOf::Pc,
        fresh: bool = true,
        idle: bool = true,
        /// The page that was open last, as the tracker writes it down.
        last: String = String::new(),
        /// Names looked for before, newest first.
        searched: Vec<String> = Vec::new(),
    }
);

group!(
    Live {
        on: bool = true,
        tab: BoardTab = BoardTab::Play,
        goto: bool = false,
        mark: bool = true,
        status: bool = true,
        met: bool = true,
        averages: bool = true,
        id: bool = true,
        done: bool = true,
        keep: bool = true,
        report: bool = true,
    }
);

group!(
    Rounds {
        on: bool = true,
        wins: bool = true,
        kills: bool = true,
        time: bool = true,
        goal: bool = true,
        future: bool = true,
        gold: bool = true,
        current: bool = true,
        sides: bool = true,
        switch: bool = true,
        overtime: bool = true,
        point: bool = true,
        tips: bool = true,
        lit: bool = true,
        size: f32 = 1.0,
        gap: f32 = 1.0,
        gold_colour: Rgb = [0xFB, 0xD4, 0x6D],
        current_colour: Rgb = [0x5C, 0x5D, 0x63],
    }
);

group!(
    People {
        platform: Platform = Platform::Pc,
        tab: ProfileTab = ProfileTab::Overview,
        playlist: Playlist = Playlist::All,
        range: Range = Range::Usual,
        accents: bool = true,
        banners: bool = true,
    }
);

group!(
    /// The Padloom logo beside players who are using Padloom right now. It is always there.
    Presence {
        tips: bool = true,
        size: f32 = 20.0,
    }
);

choice!(Letters { Padloom = "Padloom", Segoe = "Segoe UI", Bahn = "Bahnschrift", });
choice!(
    /// Team colours that can be told apart with each kind of colour blindness.
    Blind { None = "Off", Deutan = "Red-green (deutan)", Protan = "Red-green (protan)", Tritan = "Blue-yellow (tritan)", }
);

group!(
    /// How one of the three looks.
    Look {
        scale: f32 = 1.0,
        letters: f32 = 1.0,
        bold: bool = false,
        back: f32 = 0.95,
        head: f32 = 1.0,
        tip: f32 = 1.0,
        panel: f32 = 1.0,
        border: f32 = 0.55,
        line: f32 = 1.0,
        round: f32 = 8.0,
        rows: f32 = 1.0,
        gap: f32 = 0.0,
        icons: f32 = 1.0,
        badges: f32 = 1.0,
        guns: f32 = 1.0,
        shadow: bool = true,
    }
);

group!(
    Looks {
        linked: bool = false,
        report: Look = Look::default(),
        board: Look = Look::default(),
        app: Look = Look::default(),
        font: Letters = Letters::Padloom,
        report_wide: f32 = 368.0,
        blue: Rgb = [0x24, 0x51, 0x64],
        red: Rgb = [0x77, 0x19, 0x1A],
        text: Rgb = [0xF3, 0xF4, 0xF5],
        soft: Rgb = [0xB0, 0xB1, 0xB6],
        you: Rgb = [0x28, 0x28, 0x29],
        party: [Rgb; 4] = [[0xC5, 0xBD, 0x63], [0xB0, 0x61, 0x91], [0x5F, 0xA8, 0x9A], [0xC4, 0x86, 0x4E]],
        accent: Rgb = [0xD8, 0xBD, 0x86],
        hover: f32 = 1.0,
        motion: bool = true,
        motion_ms: f32 = 120.0,
        reduced: bool = false,
        contrast: bool = false,
        blind: Blind = Blind::None,
    }
);

choice!(
    /// Where on the screen something stands.
    Nine { TopLeft = "Top left", Top = "Top centre", TopRight = "Top right", Left = "Middle left", Centre = "Centre", Right = "Middle right", BottomLeft = "Bottom left", Bottom = "Bottom centre", BottomRight = "Bottom right", Custom = "Custom", }
);

/// A place: one of the nine, moved from there by so much of the measure of a screen 1080 high;
/// or its own, as the share of the free room to the left of it and above it.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Spot {
    pub at: Nine,
    pub x: f32,
    pub y: f32,
    pub margin: f32,
    pub free: [f32; 2],
}

impl Default for Spot {
    fn default() -> Self {
        spot(Nine::Centre)
    }
}

pub const fn spot(at: Nine) -> Spot {
    Spot { at, x: 0.0, y: 0.0, margin: 16.0, free: [0.5, 0.5] }
}

/// Where the three stand.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Spots {
    pub report: Spot,
    pub board: Spot,
    pub app: Spot,
}

impl Default for Spots {
    fn default() -> Self {
        Self { report: spot(Nine::Right), board: spot(Nine::Centre), app: spot(Nine::Centre) }
    }
}

group!(
    Place {
        spots: Spots = Spots::default(),
        inside: bool = true,
        edges: bool = true,
        middles: bool = true,
        others: bool = true,
        snap: f32 = 12.0,
        guides: bool = true,
        aspect: bool = false,
        adapt: bool = true,
        apart: bool = true,
        /// A place of its own for each size of screen, or for each screen.
        per_size: bool = false,
        per_monitor: bool = false,
        own: BTreeMap<String, Spots> = BTreeMap::new(),
    }
);

/// How big the warning is: from small to large, which isn't the order `choice!` would give them.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DropSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl DropSize {
    pub const ALL: &'static [DropSize] = &[DropSize::Small, DropSize::Medium, DropSize::Large];
    pub const NAMES: &'static [&'static str] = &["Small", "Medium", "Large"];
    pub fn place(self) -> usize {
        self as usize
    }
    pub fn at(n: usize) -> Self {
        Self::ALL.get(n).copied().unwrap_or_default()
    }
}

choice!(
    /// Where the warning about the defuser stands: places Siege leaves free.
    DropAt { Low = "Above the compass", High = "Under the score", Middle = "Below the crosshair", }
);

group!(
    /// The warning that the defuser was dropped and nobody has picked it up.
    Defuser {
        on: bool = true,
        /// How long it has to lie there first, in seconds.
        wait: f32 = 5.0,
        size: DropSize = DropSize::Medium,
        hide_dead: bool = true,
        place: DropAt = DropAt::Low,
        /// Moved from there by so much of the measure of a screen 1080 high.
        right: f32 = 0.0,
        up: f32 = 0.0,
    }
);

choice!(Hold { Hold = "Hold", Toggle = "Toggle", });

fn key(vk: u16, mods: &[u16]) -> Option<Hotkey> {
    Some(Hotkey { mods: mods.to_vec(), input: HotInput::Key(vk) })
}

/// The keys to begin with: Tab, F2, Alt with N, and the middle mouse button.
pub const TAB: u16 = 0x09;
pub const F2: u16 = 0x71;
pub const ESC: u16 = 0x1B;
pub const MIDDLE: u16 = 0x04;

group!(
    Keys {
        board: Option<Hotkey> = key(TAB, &[]),
        board_way: Hold = Hold::Hold,
        app: Option<Hotkey> = key(F2, &[]),
        app_way: Hold = Hold::Toggle,
        report: Option<Hotkey> = key(0x4E, &[0x12]),
        report_way: Hold = Hold::Toggle,
        all: Option<Hotkey> = None,
        away: Option<Hotkey> = None,
        /// Takes the mouse from the game for the panels, and gives it back.
        mouse: Option<Hotkey> = key(MIDDLE, &[]),
        editor: Option<Hotkey> = None,
        tab: Option<Hotkey> = None,
        career: Option<Hotkey> = None,
        play: Option<Hotkey> = None,
        view: Option<Hotkey> = None,
        fights: Option<Hotkey> = None,
        lobby: Option<Hotkey> = None,
        round: Option<Hotkey> = None,
        earlier: Option<Hotkey> = None,
        later: Option<Hotkey> = None,
        latest: Option<Hotkey> = None,
        pin: Option<Hotkey> = None,
        unpin: Option<Hotkey> = None,
        home: Option<Hotkey> = None,
        boards: Option<Hotkey> = None,
        mine: Option<Hotkey> = None,
        live: Option<Hotkey> = None,
        search: Option<Hotkey> = None,
        settings: Option<Hotkey> = None,
        reset: Option<Hotkey> = None,
        streamer: Option<Hotkey> = None,
    }
);

choice!(
    /// When the mouse reaches the report and the scoreboard. Otherwise it goes through them.
    Reach { Free = "With the game's pointer, or by key", Held = "Only while the interaction key is held", Toggled = "Only after pressing the interaction key", Never = "Never", }
);

group!(
    Touch {
        reach: Reach = Reach::Free,
        idle: f32 = 0.0,
        hover: bool = true,
        hover_ms: f32 = 120.0,
        gone_ms: f32 = 200.0,
        tip_ms: f32 = 150.0,
        tip_gone_ms: f32 = 60.0,
        safe: bool = true,
        pin: bool = true,
        outside: bool = true,
        esc: bool = true,
        wheel: bool = true,
        wheel_speed: f32 = 1.0,
        drag: bool = true,
        lock_play: bool = true,
        slack: f32 = 4.0,
        close_play: bool = true,
    }
);

group!(
    /// What isn't shown while others are watching.
    Hide {
        streamer: bool = false,
        you: bool = true,
        mates: bool = true,
        foes: bool = true,
        aliases: bool = true,
        match_id: bool = true,
        ranks: bool = false,
        party: bool = false,
        met: bool = true,
        discord: bool = true,
        proof: bool = true,
        profile: bool = false,
        stats: bool = false,
    }
);

group!(
    Notes {
        on: bool = true,
        found: bool = false,
        done: bool = false,
        fresh: bool = false,
        proved: bool = true,
        refused: bool = true,
        stale: bool = true,
        rank: bool = true,
        peak: bool = true,
        lost: bool = true,
        back: bool = false,
        update: bool = false,
        at: Nine = Nine::Top,
        stay: f32 = 4.0,
        sound: bool = false,
        mute_action: bool = true,
        mute_app: bool = true,
    }
);

group!(
    Speed {
        hz: f32 = 60.0,
        idle: bool = true,
        low: bool = false,
        still: bool = false,
        stats_min: f32 = 5.0,
        players_min: f32 = 120.0,
        boards_min: f32 = 10.0,
    }
);

/// A set of settings kept under a name, without anything of an account.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Saved {
    pub name: String,
    pub set: Value,
}

/// Which of the three something is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Which {
    Report,
    Board,
    App,
}

impl Cfg {
    pub fn look(&self, of: Which) -> &Look {
        match of {
            Which::Report => &self.looks.report,
            _ if self.looks.linked => &self.looks.report,
            Which::Board => &self.looks.board,
            Which::App => &self.looks.app,
        }
    }

    /// The two teams' colours, yours first.
    pub fn sides(&self) -> [Rgb; 2] {
        match self.looks.blind {
            Blind::None => [self.looks.blue, self.looks.red],
            Blind::Deutan => [[0x1D, 0x57, 0x8C], [0x9A, 0x55, 0x08]],
            Blind::Protan => [[0x1F, 0x5E, 0x92], [0x8C, 0x6A, 0x0A]],
            Blind::Tritan => [[0x0E, 0x6B, 0x6E], [0x96, 0x26, 0x3F]],
        }
    }

    /// Whether anything may move.
    pub fn moves(&self) -> bool {
        self.looks.motion && !self.looks.reduced && !self.speed.low
    }
}

// ---- reading, mending, sharing ----

/// A number within its limits; one that is none at all becomes what it was to begin with.
pub fn limit(v: f32, from: f32, to: f32, first: f32) -> f32 {
    if v.is_finite() { v.clamp(from, to) } else { first }
}

/// Reads them from a settings file. One value that can't be read costs only itself: it goes back
/// to what it was to begin with, and nothing else in the file is lost over it.
pub fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Cfg, D::Error> {
    Ok(read(&Value::deserialize(d)?))
}

pub fn read(given: &Value) -> Cfg {
    let mut c: Cfg = serde_json::from_value(given.clone()).unwrap_or_else(|_| piece_by_piece(given));
    // The key for the mouse was called otherwise while there was none to begin with.
    if given["keys"].get("mouse").is_none()
        && let Ok(Some(k)) = Option::<Hotkey>::deserialize(&given["keys"]["touch"])
    {
        c.keys.mouse = Some(k);
    }
    c.check();
    c
}

fn piece_by_piece(given: &Value) -> Cfg {
    let Ok(mut good) = serde_json::to_value(Cfg::default()) else { return Cfg::default() };
    let Some(groups) = given.as_object() else { return Cfg::default() };
    let fits = |v: &Value| serde_json::from_value::<Cfg>(v.clone()).is_ok();
    for (group, value) in groups {
        let was = good[group.as_str()].clone();
        good[group.as_str()] = value.clone();
        if fits(&good) {
            continue;
        }
        good[group.as_str()] = was;
        if !good[group.as_str()].is_object() {
            continue;
        }
        for (field, v) in value.as_object().into_iter().flatten() {
            let was = good[group.as_str()][field.as_str()].clone();
            good[group.as_str()][field.as_str()] = v.clone();
            if !fits(&good) {
                good[group.as_str()][field.as_str()] = was;
            }
        }
    }
    serde_json::from_value(good).unwrap_or_default()
}

impl Cfg {
    /// Puts everything within its limits, whoever wrote it.
    pub fn check(&mut self) {
        super::table::limits(self);
        self.columns.check();
        for s in [&mut self.place.spots].into_iter().chain(self.place.own.values_mut()) {
            for (spot, first) in [(&mut s.report, Nine::Right), (&mut s.board, Nine::Centre), (&mut s.app, Nine::Centre)] {
                let ok = [spot.x, spot.y, spot.margin, spot.free[0], spot.free[1]].iter().all(|v| v.is_finite());
                if !ok {
                    *spot = self::spot(first);
                }
                (spot.x, spot.y, spot.margin) = (spot.x.clamp(-4000.0, 4000.0), spot.y.clamp(-4000.0, 4000.0), spot.margin.clamp(0.0, 200.0));
                spot.free = spot.free.map(|v| v.clamp(0.0, 1.0));
            }
        }
        while self.place.own.len() > 24 {
            self.place.own.pop_first();
        }
        self.app.searched.truncate(self.app.recents_most as usize);
        self.saved.truncate(40);
        self.version = VERSION;
    }

    /// What a set of settings holds: everything but the sets themselves, what was looked for, and
    /// anything that says who somebody is.
    fn sheet(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if let Some(all) = v.as_object_mut() {
            for private in ["saved", "active", "moved"] {
                all.remove(private);
            }
        }
        if let Some(app) = v["app"].as_object_mut() {
            app.remove("searched");
            app.remove("last");
        }
        if let Some(general) = v["general"].as_object_mut() {
            general.remove("monitor");
        }
        v
    }

    /// Puts a set of settings in place of these, keeping what a set doesn't hold.
    fn take(&mut self, set: &Value) {
        let was = std::mem::take(self);
        *self = read(set);
        (self.saved, self.active, self.moved) = (was.saved, was.active, was.moved);
        (self.app.searched, self.app.last, self.general.monitor) = (was.app.searched, was.app.last, was.general.monitor);
    }

    /// The names of all the sets, the ones every Padloom has first.
    pub fn names(&self) -> Vec<String> {
        STARTERS.iter().map(|s| s.to_string()).chain(self.saved.iter().map(|s| s.name.clone()).filter(|n| !STARTERS.contains(&n.as_str()))).collect()
    }

    /// Writes the settings down under the name in use, so that changing them and changing the set
    /// never lose anything.
    fn keep(&mut self) {
        let (name, set) = (self.active.clone(), self.sheet());
        match self.saved.iter_mut().find(|s| s.name == name) {
            Some(s) => s.set = set,
            None => self.saved.push(Saved { name, set }),
        }
    }

    pub fn switch(&mut self, name: &str) {
        if name == self.active || !self.names().iter().any(|n| n == name) {
            return;
        }
        self.keep();
        let set = self.saved.iter().find(|s| s.name == name).map(|s| s.set.clone()).unwrap_or_else(|| starter(name).sheet());
        self.take(&set);
        self.active = name.to_string();
    }

    /// A new set, the same as the one in use. Says what it came to be called.
    pub fn add(&mut self, name: &str) -> String {
        let name = self.free_name(name);
        self.keep();
        let set = self.sheet();
        self.saved.push(Saved { name: name.clone(), set });
        self.active = name.clone();
        name
    }

    fn free_name(&self, name: &str) -> String {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(32).collect();
        let name = if name.is_empty() { "Mine".to_string() } else { name };
        let taken = self.names();
        if !taken.contains(&name) {
            return name;
        }
        (2..).map(|n| format!("{name} {n}")).find(|n| !taken.contains(n)).unwrap_or(name)
    }

    /// The ones every Padloom has keep their names and can't be taken away.
    pub fn is_own(&self) -> bool {
        !STARTERS.contains(&self.active.as_str())
    }

    pub fn rename(&mut self, name: &str) {
        if !self.is_own() || name.trim() == self.active {
            return;
        }
        let name = self.free_name(name);
        self.keep();
        if let Some(s) = self.saved.iter_mut().find(|s| s.name == self.active) {
            s.name = name.clone();
        }
        self.active = name;
    }

    pub fn delete(&mut self) {
        if !self.is_own() {
            return;
        }
        let gone = self.active.clone();
        self.switch(STARTERS[0]);
        self.saved.retain(|s| s.name != gone);
    }

    /// The set in use goes back to how it began.
    pub fn reset(&mut self) {
        let set = starter(&self.active).sheet();
        self.take(&set);
    }

    /// The set in use as words to give to somebody else. Nothing of an account is in it: there is
    /// nothing of one in these settings.
    pub fn export(&self) -> String {
        let v = serde_json::json!({ "padloom_siege": VERSION, "name": self.active, "set": self.sheet() });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    /// Adds a set somebody gave. Nothing changes if it isn't one.
    pub fn import(&mut self, words: &str) -> Result<String, &'static str> {
        const NOT_ONE: &str = "This isn't a set of Padloom's Siege settings.";
        if words.len() > 1 << 20 {
            return Err(NOT_ONE);
        }
        let v: Value = serde_json::from_str(words.trim()).map_err(|_| NOT_ONE)?;
        let version = v["padloom_siege"].as_u64().ok_or(NOT_ONE)?;
        if version > VERSION as u64 {
            return Err("These settings come from a newer Padloom. Update Padloom first.");
        }
        if !v["set"].is_object() {
            return Err(NOT_ONE);
        }
        let mut set = read(&v["set"]);
        set.general.monitor.clear();
        let name = self.free_name(v["name"].as_str().unwrap_or("Imported"));
        self.keep();
        self.take(&set.sheet());
        self.active = name.clone();
        self.keep();
        Ok(name)
    }
}

/// The sets every Padloom has.
pub const STARTERS: [&str; 5] = ["Default", "Competitive", "Minimal", "Detailed", "Streaming"];

pub fn starter(name: &str) -> Cfg {
    let mut c = Cfg::default();
    match name {
        "Competitive" => {
            Preset::Competitive.put(&mut c);
            (c.report.timer, c.report.stay, c.report.hides) = (true, 12.0, Hides::Picks);
            (c.board.tab, c.board.remember_tab) = (BoardTab::Play, false);
            c.app.page = Page::Live;
        }
        "Minimal" => {
            Preset::Minimal.put(&mut c);
            c.columns = Columns::compact();
            (c.report.timer, c.report.stay) = (true, 8.0);
            (c.detail.compact, c.detail.timeline, c.board.averages, c.board.compact) = (true, false, false, true);
            c.notes.on = false;
        }
        "Detailed" => {
            c.columns = Columns::detailed();
            (c.detail.shade, c.detail.most, c.board.best, c.report.opens) = (true, 12.0, true, Opens::Newest);
        }
        "Streaming" => {
            c.hide.streamer = true;
            (c.report.hides, c.notes.on) = (Hides::Picks, false);
        }
        _ => {}
    }
    c.active = name.to_string();
    c
}

choice!(
    /// Looks to begin from.
    Preset { Default = "Default Padloom", Competitive = "Competitive", Compact = "Compact", Minimal = "Minimal", Contrast = "High contrast", Large = "Large text", }
);

impl Preset {
    /// Puts this look in place of the one there is. Colours chosen by hand go too, places stay.
    pub fn put(self, c: &mut Cfg) {
        c.looks = Looks::default();
        let looks = &mut c.looks;
        let each = |looks: &mut Looks, f: &dyn Fn(&mut Look)| [&mut looks.report, &mut looks.board, &mut looks.app].into_iter().for_each(f);
        match self {
            Preset::Default => {}
            Preset::Competitive => {
                (looks.motion, looks.reduced) = (false, true);
                each(looks, &|l| (l.back, l.shadow, l.round, l.rows) = (1.0, false, 4.0, 0.96));
            }
            Preset::Compact => each(looks, &|l| (l.scale, l.rows, l.icons) = (0.9, 0.84, 0.9)),
            Preset::Minimal => each(looks, &|l| (l.back, l.border, l.shadow, l.rows) = (0.88, 0.0, false, 0.9)),
            Preset::Contrast => {
                (looks.contrast, looks.text, looks.soft) = (true, [0xFF; 3], [0xE0; 3]);
                each(looks, &|l| (l.back, l.border, l.line) = (1.0, 1.0, 1.5));
            }
            Preset::Large => each(looks, &|l| (l.letters, l.rows, l.icons) = (1.18, 1.1, 1.08)),
        }
    }
}

impl Cfg {
    /// Brings over the one switch an older Padloom had, with the after-match card. Where the
    /// report stood was never anybody's choice, so it goes to its new place.
    pub fn bring_over(&mut self, damage: Option<bool>) {
        if let (false, Some(on)) = (std::mem::replace(&mut self.moved, true), damage) {
            self.report.on = on;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn it_begins_as_it_was_asked_to() {
        let c = Cfg::default();
        assert_eq!((c.place.spots.report.at, c.place.spots.board.at, c.place.spots.app.at, c.place.spots.report.margin), (Nine::Right, Nine::Centre, Nine::Centre, 16.0));
        let label = |k: &Option<Hotkey>| k.as_ref().unwrap().label();
        assert_eq!((label(&c.keys.board), label(&c.keys.app), label(&c.keys.report)), ("Tab".into(), "F2".into(), "Alt + N".into()));
        assert_eq!((c.keys.board_way, c.keys.app_way, c.keys.report_way), (Hold::Hold, Hold::Toggle, Hold::Toggle));
        assert_eq!((c.report.at_end, c.report.after_death, c.report.timer, c.report.hides, c.report.view), (true, false, false, Hides::Prep, View::Fights));
        assert_eq!((c.board.tab, c.board.remember_tab, c.board.at_end, c.app.page, c.app.live_first, c.app.dim), (BoardTab::Career, true, false, Page::Home, true, false));
        assert_eq!((c.touch.hover_ms, c.touch.gone_ms, c.looks.report.back, c.looks.report.scale), (120.0, 200.0, 0.95, 1.0));
        assert_eq!((c.presence.tips, c.presence.size, c.hide.streamer), (true, 20.0, false));
        // The supplied scoreboard's columns add up to the room it has for them.
        let wide = |l: &[Column]| l.iter().filter(|c| c.on).map(|c| c.wide).sum::<f32>();
        assert_eq!((wide(&c.columns.career), wide(&c.columns.play)), (1054.0, 1054.0));
        // Nothing of it is changed by being put within its limits.
        let mut checked = c.clone();
        checked.check();
        assert_eq!(checked, c);
    }

    #[test]
    fn one_bad_value_costs_only_itself() {
        let c = read(&json!({"report": {"stay": "soon", "delay": 3.0, "hides": "Never"}, "board": {"tab": "Play", "ping_high": 1e9}, "looks": 5, "touch": {"hover_ms": 90.0}, "presence": {"glow": true, "glow_by": 0.5, "size": 24.0}, "nonsense": {"a": 1}}));
        assert_eq!((c.report.stay, c.report.delay, c.report.hides, c.board.tab, c.touch.hover_ms), (20.0, 3.0, Hides::Never, BoardTab::Play, 90.0));
        assert_eq!((c.looks, c.board.ping_high < 1e4), (Looks::default(), true));
        // What there no longer is, like the glow the logos had, is passed over.
        assert_eq!(c.presence, Presence { size: 24.0, ..Default::default() });
        for nothing in [json!(null), json!([]), json!("x"), json!({})] {
            assert_eq!(read(&nothing), Cfg::default());
        }
        // Where one value belongs a whole group is no reason to fall over either.
        for key in serde_json::to_value(Cfg::default()).unwrap().as_object().unwrap().keys() {
            for odd in [json!({"a": {"b": 1}}), json!([1]), json!("x"), json!(null), json!(-1.5)] {
                let c = read(&json!({ (key.as_str()): odd, "touch": {"hover_ms": 90.0} }));
                assert!(key == "touch" || c.touch.hover_ms == 90.0, "{key}");
            }
        }
        // And neither is the rest of Padloom's settings lost over it.
        let all: crate::model::Config = serde_json::from_value(json!({"poll_hz": 500, "siege": {"report": {"on": 7}}})).unwrap();
        assert_eq!((all.poll_hz, all.siege.report.on), (500, true));
    }

    #[test]
    fn columns_are_mended() {
        let c = read(&json!({"columns": {"play": [{"what": "Ping", "on": true, "wide": 3.0}, {"what": "Name", "on": false, "wide": 20.0}, {"what": "Ping", "on": true, "wide": 90.0}, {"what": "Flex", "on": true, "wide": 90.0}]}}));
        let play = &c.columns.play;
        assert_eq!((play[0].what, play[0].on, play[0].wide, play[1].what, play[1].wide), (Col::Name, true, 150.0, Col::Ping, 36.0));
        assert_eq!((play.len(), play.iter().filter(|c| c.what == Col::Ping).count(), play.iter().filter(|c| c.on).count()), (PLAY.len(), 1, 2));
        // Columns written down before there was one for the rank of the season get it beside the
        // highest one, wherever that was put, and only where it is shown.
        let of = |on: bool| {
            let max = json!({"what": "Max", "on": on, "wide": 72.0});
            let c = read(&json!({"columns": {"play": [{"what": "Name", "on": true, "wide": 404.0}, max, {"what": "Score", "on": true, "wide": 68.0}]}}));
            c.columns.play[..4].iter().map(|c| (c.what, c.on)).collect::<Vec<_>>()
        };
        assert_eq!(of(true), [(Col::Name, true), (Col::Rank, true), (Col::Max, true), (Col::Score, true)]);
        assert_eq!(of(false), [(Col::Name, true), (Col::Rank, false), (Col::Max, false), (Col::Score, true)]);
        // Turned off later on it stays off.
        let c = read(&json!({"columns": {"play": [{"what": "Max", "on": true, "wide": 72.0}, {"what": "Rank", "on": false, "wide": 68.0}]}}));
        assert!(c.columns.play.iter().any(|c| c.what == Col::Rank && !c.on));
    }

    #[test]
    fn sets_of_settings_keep_their_own() {
        let mut c = Cfg::default();
        c.report.stay = 33.0;
        c.app.searched = vec!["Nordwind".into()];
        c.switch("Streaming");
        assert_eq!((c.hide.streamer, c.report.stay, c.active.as_str(), c.app.searched.len()), (true, 20.0, "Streaming", 1));
        c.report.stay = 9.0;
        c.switch("Default");
        assert_eq!((c.hide.streamer, c.report.stay), (false, 33.0));
        // A copy goes its own way.
        assert_eq!((c.add(" Default "), c.is_own()), ("Default 2".into(), true));
        c.report.stay = 5.0;
        c.rename("Mine");
        c.switch("Default");
        assert_eq!(c.report.stay, 33.0);
        c.switch("Mine");
        assert_eq!((c.report.stay, c.names().len()), (5.0, 6));
        c.delete();
        assert_eq!((c.active.as_str(), c.report.stay, c.names().len()), ("Default", 33.0, 5));
        // Those every Padloom has stay, and go back to how they began.
        c.delete();
        c.rename("Other");
        c.reset();
        assert_eq!((c.active.as_str(), c.names().len(), c.report.stay), ("Default", 5, 20.0));
        c.switch("nowhere");
        assert_eq!(c.active, "Default");
    }

    #[test]
    fn a_set_can_be_given_to_somebody_else() {
        let mut c = Cfg::default();
        (c.report.stay, c.general.monitor) = (44.0, r"\\.\DISPLAY2".into());
        c.app.searched = vec!["Nordwind".into()];
        let words = c.export();
        assert!(!words.contains("Nordwind") && !words.contains("DISPLAY2"));
        let mut other = Cfg::default();
        other.report.stay = 7.0;
        assert_eq!(other.import(&words), Ok("Default 2".into()));
        assert_eq!(other.report.stay, 44.0);
        other.switch("Default");
        assert_eq!(other.report.stay, 7.0);
        // What isn't one changes nothing.
        let was = other.clone();
        for bad in ["", "{}", "[1]", r#"{"padloom_siege":1}"#, r#"{"padloom_siege":99,"set":{}}"#, r#"{"padloom_siege":1,"set":[]}"#] {
            assert!(other.import(bad).is_err(), "{bad}");
        }
        assert_eq!(other, was);
    }

    #[test]
    fn an_older_padlooms_choices_are_brought_over_once() {
        let old = |card: serde_json::Value| {
            let mut c: crate::model::Config = serde_json::from_value(json!({ "match_card": card })).unwrap();
            c.migrate();
            c
        };
        // It was turned off on purpose, and stays off; the rest is as it comes.
        let mut c = old(json!({ "on": true, "damage": false }));
        assert_eq!((c.siege.report.on, c.siege.board.on, c.siege.place.spots.report.at), (false, true, Nine::Right));
        // Once is enough: what is chosen since then counts.
        c.siege.report.on = true;
        c.match_card.damage = Some(false);
        c.migrate();
        assert!(c.siege.report.on && old(json!({ "on": true })).siege.report.on);
        // Written down, the old switch is gone.
        assert!(serde_json::to_value(&c).unwrap()["match_card"].get("damage").is_none());
    }

    #[test]
    fn looks_to_begin_from() {
        for p in Preset::ALL {
            let mut c = Cfg::default();
            p.put(&mut c);
            let was = c.clone();
            c.check();
            assert_eq!(c, was, "{p:?}");
            assert_eq!(*p == Preset::Default, c == Cfg::default());
        }
        for name in STARTERS {
            let mut c = starter(name);
            let was = c.clone();
            c.check();
            assert_eq!(c, was, "{name}");
        }
    }

    #[test]
    fn the_middle_button_is_for_the_mouse_unless_another_key_was_given_it() {
        let middle = Cfg::default().keys.mouse;
        assert_eq!(middle.as_ref().map(|k| (k.mods.len(), k.input)), Some((0, HotInput::Key(MIDDLE))));
        // As it was written down before there was one to begin with.
        assert_eq!(read(&json!({"keys": {"touch": null}})).keys.mouse, middle);
        assert_eq!(read(&json!({"keys": 7})).keys.mouse, middle);
        let own = json!({"mods": [], "input": {"Key": 0x58}});
        assert_eq!(read(&json!({"keys": {"touch": own}})).keys.mouse.map(|k| k.input), Some(HotInput::Key(0x58)));
        // Taken away it stays away.
        assert_eq!(read(&json!({"keys": {"touch": own, "mouse": null}})).keys.mouse, None);
    }
}
