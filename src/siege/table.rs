//! Every setting of what is shown over Siege: where it stands on the settings page, what it is
//! called, what it does, its limits, and what it needs to do anything. The page is drawn from
//! this list, a search goes through it, and a value from a file is held to it.

use super::cfg::*;
use crate::scripts::Hotkey;
use std::sync::OnceLock;

choice!(
    /// The sections of the settings page, in their order.
    Part {
        General = "General", Report = "Damage Report", Detail = "Damage Report Details", Board = "Scoreboard", Columns = "Scoreboard Columns", App = "Full Application Overlay", Live = "Live Match", Rounds = "Round History", Defuser = "Defuser Warning",
        People = "Player Profiles", Account = "Discord and Account", Looks = "Appearance", Place = "Position and Layout", Keys = "Hotkeys", Touch = "Interaction", Hide = "Privacy and Streaming", Notes = "Notifications",
        Speed = "Performance", Sets = "Configuration Profiles", Advanced = "Advanced", Health = "Diagnostics",
    }
);

type Of<T> = fn(&mut Cfg) -> &mut T;

#[derive(Clone, Copy)]
pub enum Kind {
    Switch(Of<bool>),
    /// A number: its limits, how fine, and what it is written with.
    Number(Of<f32>, [f32; 3], &'static str),
    /// A share of one, written in percent.
    Share(Of<f32>, [f32; 2]),
    Pick(fn(&Cfg) -> usize, fn(&mut Cfg, usize), &'static [&'static str]),
    Colour(Of<Rgb>),
    Key(Of<Option<Hotkey>>),
}

pub struct Setting {
    pub part: Part,
    /// The heading it stands under.
    pub under: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub kind: Kind,
    /// What has to be so for it to do anything, and what to say when it isn't.
    pub needs: Option<(fn(&Cfg) -> bool, &'static str)>,
    /// Shown only when asked for more.
    pub more: bool,
}

impl Setting {
    /// Why it does nothing as things are, if it doesn't.
    pub fn idle(&self, c: &Cfg) -> Option<&'static str> {
        let part: Option<(bool, &'static str)> = match self.part {
            Part::General | Part::Account | Part::Notes | Part::People | Part::Hide => None,
            _ if !c.general.on => Some((false, "Everything over Siege is turned off, under General.")),
            Part::Report | Part::Detail => Some((c.report.on, "The damage report is turned off.")),
            Part::Board => Some((c.board.on, "The scoreboard is turned off.")),
            Part::App => Some((c.app.on, "The application overlay is turned off.")),
            Part::Defuser => Some((c.defuser.on, "The defuser warning is turned off.")),
            _ => None,
        };
        // What turns the thing itself on is never idle.
        let switch = matches!(self.kind, Kind::Switch(of) if std::ptr::fn_addr_eq(of, REPORT_ON) || std::ptr::fn_addr_eq(of, BOARD_ON) || std::ptr::fn_addr_eq(of, APP_ON) || std::ptr::fn_addr_eq(of, DEFUSER_ON));
        part.filter(|p| !p.0 && (!switch || !c.general.on)).map(|p| p.1).or_else(|| self.needs.filter(|n| !n.0(c)).map(|n| n.1))
    }

    /// Whether it is as it was to begin with.
    #[cfg(test)]
    pub fn untouched(&self, c: &Cfg, first: &Cfg) -> bool {
        let (mut c, mut first) = (c.clone(), first.clone());
        match self.kind {
            Kind::Switch(of) => of(&mut c) == of(&mut first),
            Kind::Number(of, ..) | Kind::Share(of, _) => (*of(&mut c) - *of(&mut first)).abs() < 1e-4,
            Kind::Pick(get, ..) => get(&c) == get(&first),
            Kind::Colour(of) => of(&mut c) == of(&mut first),
            Kind::Key(of) => of(&mut c) == of(&mut first),
        }
    }

    pub fn reset(&self, c: &mut Cfg, first: &Cfg) {
        let mut first = first.clone();
        match self.kind {
            Kind::Switch(of) => *of(c) = *of(&mut first),
            Kind::Number(of, ..) | Kind::Share(of, _) => *of(c) = *of(&mut first),
            Kind::Pick(get, set, _) => set(c, get(&first)),
            Kind::Colour(of) => *of(c) = *of(&mut first),
            Kind::Key(of) => *of(c) = of(&mut first).take(),
        }
    }
}

const REPORT_ON: Of<bool> = |c| &mut c.report.on;
const BOARD_ON: Of<bool> = |c| &mut c.board.on;
const DEFUSER_ON: Of<bool> = |c| &mut c.defuser.on;
const APP_ON: Of<bool> = |c| &mut c.app.on;

struct List {
    part: Part,
    under: &'static str,
    all: Vec<Setting>,
}

impl List {
    fn part(&mut self, part: Part) {
        (self.part, self.under) = (part, "");
    }
    fn head(&mut self, under: &'static str) {
        self.under = under;
    }
    fn put(&mut self, name: &'static str, about: &'static str, kind: Kind) -> &mut Setting {
        self.all.push(Setting { part: self.part, under: self.under, name, about, kind, needs: None, more: false });
        self.all.last_mut().unwrap()
    }
    fn on(&mut self, name: &'static str, about: &'static str, of: Of<bool>) -> &mut Setting {
        self.put(name, about, Kind::Switch(of))
    }
    fn number(&mut self, name: &'static str, about: &'static str, of: Of<f32>, limits: [f32; 3], unit: &'static str) -> &mut Setting {
        self.put(name, about, Kind::Number(of, limits, unit))
    }
    fn share(&mut self, name: &'static str, about: &'static str, of: Of<f32>, limits: [f32; 2]) -> &mut Setting {
        self.put(name, about, Kind::Share(of, limits))
    }
    fn colour(&mut self, name: &'static str, about: &'static str, of: Of<Rgb>) -> &mut Setting {
        self.put(name, about, Kind::Colour(of))
    }
    fn key(&mut self, name: &'static str, about: &'static str, of: Of<Option<Hotkey>>) -> &mut Setting {
        self.put(name, about, Kind::Key(of))
    }
}

/// So that `needs` and `more` can follow what `List` hands back.
trait After {
    fn so(self, so: fn(&Cfg) -> bool, why: &'static str) -> Self;
    fn later(self) -> Self;
}

impl After for &mut Setting {
    fn so(self, so: fn(&Cfg) -> bool, why: &'static str) -> Self {
        self.needs = Some((so, why));
        self
    }
    fn later(self) -> Self {
        self.more = true;
        self
    }
}

macro_rules! pick {
    ($l:ident, $name:expr, $about:expr, $kind:ident, |$c:ident| $of:expr) => {
        $l.put($name, $about, Kind::Pick(|$c: &Cfg| $of.place(), |$c: &mut Cfg, n: usize| $of = $kind::at(n), $kind::NAMES))
    };
}

pub fn all() -> &'static [Setting] {
    static ALL: OnceLock<Vec<Setting>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut l = List { part: Part::General, under: "", all: Vec::new() };
        general(&mut l);
        report(&mut l);
        detail(&mut l);
        board(&mut l);
        app(&mut l);
        live(&mut l);
        defuser(&mut l);
        people(&mut l);
        looks(&mut l);
        place(&mut l);
        keys(&mut l);
        touch(&mut l);
        hide(&mut l);
        notes(&mut l);
        speed(&mut l);
        l.all
    })
}

/// Holds every number to its limits.
pub fn limits(c: &mut Cfg) {
    let mut first = Cfg::default();
    for s in all() {
        match s.kind {
            Kind::Number(of, [from, to, _], _) | Kind::Share(of, [from, to]) => *of(c) = limit(*of(c), from, to, *of(&mut first)),
            _ => {}
        }
    }
}

fn general(l: &mut List) {
    l.part(Part::General);
    l.on("Show Padloom over Siege", "Turns the damage report, the scoreboard and the application overlay on or off together. The Tracker tab goes on as before.", |c| &mut c.general.on);
    l.on("Damage report", "Comes up by itself when a round ends.", REPORT_ON);
    l.on("Scoreboard", "Up while its key is held.", BOARD_ON);
    l.on("Application overlay", "The whole tracker over the game.", APP_ON);
    l.on("Defuser warning", "When your team's defuser lies on the ground.", DEFUSER_ON);
    l.head("When Siege isn't in front");
    l.on("Only while Siege is in front", "Everything goes while another window is in front, and comes back with the game. Off, the keys work over any window.", |c| &mut c.general.only_siege);
    l.on("Hide while Siege is minimised", "", |c| &mut c.general.hide_minimised).so(|c| !c.general.only_siege, "Only while Siege is in front already covers this.");
    l.on("Bring panels back with the game", "What was open before you left the game is open again when you return.", |c| &mut c.general.restore);
    l.head("When it stays away");
    l.on("Hide outside of matches", "In Siege's menus, with no match on.", |c| &mut c.general.hide_menu);
    l.on("Show while spectating", "After you died, while the round goes on.", |c| &mut c.general.spectating);
    l.head("What is remembered");
    l.on("Remember positions and sizes", "What you drag or resize over the game stays that way next time.", |c| &mut c.general.remember_spots);
    l.head("Help");
    l.on("Show tooltips", "Short explanations next to what the pointer rests on.", |c| &mut c.general.tips);
}

fn report(l: &mut List) {
    l.part(Part::Report);
    l.on("Show the damage report", "", REPORT_ON);
    l.head("When it comes up");
    l.on("When a round ends", "", |c| &mut c.report.at_end);
    l.on("After the last round of a match", "", |c| &mut c.report.after_match).so(|c| c.report.at_end, "It doesn't come up when a round ends.");
    l.on("After you die", "Shows the rounds that are over. The hits of a round are only known once it has ended.", |c| &mut c.report.after_death);
    l.number("Wait before showing", "", |c| &mut c.report.delay, [0.0, 10.0, 0.5], "s").later();
    l.head("When it goes");
    pick!(l, "Goes away", "", Hides, |c| c.report.hides);
    l.on("Also after a fixed time", "", |c| &mut c.report.timer);
    l.number("Time on screen", "", |c| &mut c.report.stay, [3.0, 90.0, 1.0], "s").so(|c| c.report.timer, "It has no fixed time.");
    l.on("Stop the time while the pointer is on it", "", |c| &mut c.report.pause_hover).so(|c| c.report.timer, "It has no fixed time.").later();
    l.on("Stop the time while a fight is pinned", "", |c| &mut c.report.pause_pin).so(|c| c.report.timer, "It has no fixed time.").later();
    l.head("Beside the other panels");
    l.on("Hide while the scoreboard is up", "", |c| &mut c.report.hide_for_board);
    l.on("Come back after the scoreboard", "", |c| &mut c.report.back_after_board).so(|c| c.report.hide_for_board, "It doesn't hide for the scoreboard.").later();
    l.on("Hide while the application overlay is open", "", |c| &mut c.report.hide_for_app);
    l.on("Come back after the application overlay", "", |c| &mut c.report.back_after_app).so(|c| c.report.hide_for_app, "It doesn't hide for the application overlay.").later();
    l.head("What it opens on");
    pick!(l, "Page", "", View, |c| c.report.view).so(|c| !c.report.remember_view, "It opens on the page you looked at last.");
    l.on("Open on the page you looked at last", "", |c| &mut c.report.remember_view);
    l.on("Jump to the latest round", "Off, the round you are looking back at stays when a new one comes in.", |c| &mut c.report.latest);
    pick!(l, "Order of the fights", "", Sort, |c| c.report.sort);
    pick!(l, "Fight opened by itself", "Its breakdown is there as soon as the report comes up.", Opens, |c| c.report.opens).so(|c| c.detail.expand, "Breakdowns are turned off, under Damage Report Details.");
    l.head("What it counts");
    l.on("Fights without damage", "A trade or an assist that cost nobody health.", |c| &mut c.report.empty);
    l.on("Friendly fire", "", |c| &mut c.report.friendly);
    l.on("Damage to yourself", "", |c| &mut c.report.own);
    l.on("Gadgets", "", |c| &mut c.report.gadgets);
    l.on("Explosives", "", |c| &mut c.report.blasts);
    l.on("Falls, fire and other surroundings", "", |c| &mut c.report.surroundings);
    l.head("What a line says");
    l.on("Kills", "", |c| &mut c.report.kills);
    l.on("Deaths", "", |c| &mut c.report.deaths);
    l.on("Headshots", "", |c| &mut c.report.headshots);
    l.on("Knockdowns", "", |c| &mut c.report.downs);
    l.on("Assists", "", |c| &mut c.report.assists);
    l.on("Trades", "", |c| &mut c.report.trades);
    l.on("Health they had left", "", |c| &mut c.report.left);
    l.on("Times", "", |c| &mut c.report.times);
}

fn detail(l: &mut List) {
    l.part(Part::Detail);
    l.head("The list");
    l.on("Compact lines", "", |c| &mut c.detail.compact);
    l.number("Fights before it scrolls", "", |c| &mut c.detail.most, [3.0, 16.0, 1.0], "");
    l.on("Operator pictures", "", |c| &mut c.detail.op_icons);
    l.on("Operator names", "", |c| &mut c.detail.op_names);
    l.on("Player names", "Off, players are told by their operators.", |c| &mut c.detail.names);
    l.on("Gun pictures", "", |c| &mut c.detail.gun_icons);
    l.on("Gun names", "", |c| &mut c.detail.gun_names);
    l.on("Damage figures", "", |c| &mut c.detail.values);
    l.on("Number of hits", "", |c| &mut c.detail.counts);
    l.head("Body models");
    l.on("Show body models", "", |c| &mut c.detail.bodies);
    l.on("Damage of each part", "", |c| &mut c.detail.limb_damage).so(|c| c.detail.bodies, "Body models are turned off.");
    l.on("Hits of each part", "", |c| &mut c.detail.limb_counts).so(|c| c.detail.bodies, "Body models are turned off.");
    l.on("Mark where the last hit landed", "", |c| &mut c.detail.fatal).so(|c| c.detail.bodies, "Body models are turned off.");
    l.on("Shade parts by their damage", "The more damage, the stronger the colour.", |c| &mut c.detail.shade).so(|c| c.detail.bodies, "Body models are turned off.");
    l.on("Tooltips of each part", "", |c| &mut c.detail.body_tips).so(|c| c.detail.bodies && c.general.tips, "Body models or tooltips are turned off.");
    l.share("Size of the body models", "", |c| &mut c.detail.body_size, [0.8, 1.3]).so(|c| c.detail.bodies, "Body models are turned off.").later();
    l.head("The breakdown of a fight");
    const NO: &str = "Breakdowns are turned off.";
    l.on("Show a breakdown beside the report", "Point at a fight to see it hit by hit.", |c| &mut c.detail.expand);
    pick!(l, "Which side it opens on", "", Side, |c| c.detail.side).so(|c| c.detail.expand, NO);
    l.number("Its width", "", |c| &mut c.detail.wide, [330.0, 440.0, 2.0], "px").so(|c| c.detail.expand, NO).later();
    l.share("Its scale", "", |c| &mut c.detail.scale, [0.8, 1.25]).so(|c| c.detail.expand, NO).later();
    l.on("Damage you did", "", |c| &mut c.detail.out).so(|c| c.detail.expand, NO);
    l.on("Damage you took", "", |c| &mut c.detail.into).so(|c| c.detail.expand, NO);
    l.on("Distance", "", |c| &mut c.detail.far).so(|c| c.detail.expand, NO);
    l.on("Rooms", "", |c| &mut c.detail.rooms).so(|c| c.detail.expand, NO);
    l.on("Floors", "", |c| &mut c.detail.floors).so(|c| c.detail.expand && c.detail.rooms, "Rooms are turned off.");
    l.on("Who hit first", "", |c| &mut c.detail.first).so(|c| c.detail.expand, NO);
    l.on("How soon the other hit back", "", |c| &mut c.detail.reply).so(|c| c.detail.expand, NO);
    l.on("How long it lasted", "", |c| &mut c.detail.length).so(|c| c.detail.expand, NO);
    l.on("Trades", "Who avenged whom, and how soon.", |c| &mut c.detail.trades).so(|c| c.detail.expand, NO);
    l.on("List of every hit", "", |c| &mut c.detail.timeline).so(|c| c.detail.expand, NO);
    l.head("The health chart");
    const FLAT: &str = "The health chart is turned off.";
    l.on("Show the health chart", "", |c| &mut c.detail.graph).so(|c| c.detail.expand, NO);
    l.share("Its height", "", |c| &mut c.detail.graph_high, [0.8, 1.6]).so(|c| c.detail.expand && c.detail.graph, FLAT).later();
    l.on("Dots on the hits", "", |c| &mut c.detail.marks).so(|c| c.detail.expand && c.detail.graph, FLAT);
    l.on("Ring around the dot you point at", "", |c| &mut c.detail.rings).so(|c| c.detail.expand && c.detail.graph && c.detail.marks, "The dots are turned off.");
    l.on("Times under the chart", "", |c| &mut c.detail.graph_times).so(|c| c.detail.expand && c.detail.graph, FLAT);
    l.on("Tooltips of the hits", "", |c| &mut c.detail.graph_tips).so(|c| c.detail.expand && c.detail.graph && c.general.tips, "The health chart or tooltips are turned off.");
    l.head("Whole Lobby");
    const ALONE: &str = "Details of the other players are turned off.";
    l.on("Details of the other players", "", |c| &mut c.detail.lobby);
    pick!(l, "Listed", "By team, the players come first and then every fight in order. By player, each player's fights are under their name.", By, |c| c.detail.lobby_by);
    l.on("Summary of a player", "Whom they hit and who hit them.", |c| &mut c.detail.lobby_sums).so(|c| c.detail.lobby && c.detail.expand, ALONE);
    l.on("Single fights", "", |c| &mut c.detail.lobby_fights).so(|c| c.detail.lobby && c.detail.expand, ALONE);
    l.on("Body models", "", |c| &mut c.detail.lobby_bodies).so(|c| c.detail.lobby && c.detail.expand && c.detail.bodies, ALONE);
    l.on("Health charts", "", |c| &mut c.detail.lobby_graphs).so(|c| c.detail.lobby && c.detail.expand && c.detail.graph, ALONE);
}

fn board(l: &mut List) {
    l.part(Part::Board);
    l.on("Show the scoreboard", "Its key is under Hotkeys.", BOARD_ON);
    pick!(l, "Siege's own scoreboard", "Tab opens Siege's own scoreboard too, and Padloom can't stop it. Covering it draws Padloom's solid and in the middle. To see only one of them, give Siege's another key in Siege's own controls.", Native, |c| c.board.native);
    l.head("What it opens on");
    pick!(l, "Page", "", BoardTab, |c| c.board.tab);
    l.on("Open on the page you looked at last", "", |c| &mut c.board.remember_tab);
    pick!(l, "Playlist of the careers", "", Playlist, |c| c.board.playlist);
    l.head("When it comes up by itself");
    l.on("While operators are chosen", "", |c| &mut c.board.in_picks);
    l.on("During preparation", "", |c| &mut c.board.in_prep);
    l.on("When a round ends", "", |c| &mut c.board.at_end);
    l.on("After you die", "", |c| &mut c.board.after_death);
    l.on("When the match ends", "", |c| &mut c.board.at_match_end);
    l.number("For how long", "", |c| &mut c.board.stay, [2.0, 60.0, 1.0], "s").so(|c| c.board.in_picks || c.board.in_prep || c.board.at_end || c.board.after_death || c.board.at_match_end, "It never comes up by itself.");
    l.head("When it goes");
    l.on("Never during the action phase", "Its key does nothing then.", |c| &mut c.board.hide_action);
    l.on("Escape closes it", "When it was opened by a press, or came up by itself.", |c| &mut c.board.esc);
    l.on("Stay while the pointer is on it", "Letting go of the key doesn't close it while something on it is pinned or pointed at.", |c| &mut c.board.stay_touched).later();
    l.head("The players");
    l.on("Pictures of the players", "Where no operator is known yet.", |c| &mut c.board.avatars);
    l.on("Operators being played", "", |c| &mut c.board.ops);
    l.on("Slot numbers", "", |c| &mut c.board.slots);
    l.on("Who plays together", "", |c| &mut c.board.party);
    l.on("Tint your party's rows", "", |c| &mut c.board.party_lit).so(|c| c.board.party, "Who plays together is turned off.").later();
    l.on("Tint your own row", "", |c| &mut c.board.you_lit);
    l.on("Cross out who is dead", "A red cross over the operator, and the name in red, until the next round.", |c| &mut c.board.fallen);
    l.on("Keep you at the top", "", |c| &mut c.board.you_top);
    l.on("Matches with them before", "", |c| &mut c.board.met);
    l.on("Player details on a click", "", |c| &mut c.board.details);
    l.on("Open profiles from the details", "", |c| &mut c.board.actions).so(|c| c.board.details, "Player details are turned off.").later();
    l.head("Sorting");
    l.on("Sort by clicking a heading", "The two teams stay apart.", |c| &mut c.board.sorting);
    l.on("Remember the order", "", |c| &mut c.board.remember_sort).so(|c| c.board.sorting, "Sorting is turned off.");
    l.on("Hold still while the pointer is on it", "", |c| &mut c.board.freeze).so(|c| c.board.sorting, "Sorting is turned off.").later();
    l.head("Operators played this match");
    const NONE: &str = "The list of operators played is turned off.";
    l.on("Show them by pointing at a player", "", |c| &mut c.board.history);
    l.on("Attackers", "", |c| &mut c.board.history_atk).so(|c| c.board.history, NONE);
    l.on("Defenders", "", |c| &mut c.board.history_def).so(|c| c.board.history, NONE);
    l.on("Number of rounds", "", |c| &mut c.board.history_counts).so(|c| c.board.history, NONE);
    l.on("Count the round being played", "Only operators everybody can already see.", |c| &mut c.board.history_live).so(|c| c.board.history, NONE).later();
    l.on("Mark the one being played", "", |c| &mut c.board.history_mark).so(|c| c.board.history, NONE).later();
    pick!(l, "Their order", "", HistorySort, |c| c.board.history_sort).so(|c| c.board.history, NONE).later();
    l.number("Wait before showing", "", |c| &mut c.board.history_ms, [0.0, 600.0, 10.0], "ms").so(|c| c.board.history, NONE).later();
    l.share("Size of the list", "", |c| &mut c.board.history_scale, [0.8, 1.5]).so(|c| c.board.history, NONE).later();
    l.on("Pin it with a click", "", |c| &mut c.board.history_pin).so(|c| c.board.history, NONE).later();
    l.head("Around the players");
    l.on("Operator bans", "", |c| &mut c.board.bans);
    l.on("Team averages", "", |c| &mut c.board.averages);
    l.on("Scores", "", |c| &mut c.board.scores);
    l.on("Attack and defence", "", |c| &mut c.board.sides);
    l.on("Wins still needed", "", |c| &mut c.board.away);
    l.on("Round number", "", |c| &mut c.board.number);
    l.on("Map", "", |c| &mut c.board.map);
    l.on("Game mode", "", |c| &mut c.board.mode);
    l.on("Playlist", "", |c| &mut c.board.kind);
    l.on("Match ID", "", |c| &mut c.board.match_id).so(|c| c.board.footer, "The bottom line is turned off.");
    l.on("Bottom line", "", |c| &mut c.board.footer);
    l.on("Key hints", "", |c| &mut c.board.hints).so(|c| c.board.footer, "The bottom line is turned off.");
    l.head("Figures");
    l.on("Colour the ping", "", |c| &mut c.board.ping_colours);
    l.number("High ping", "", |c| &mut c.board.ping_high, [40.0, 300.0, 5.0], "ms").so(|c| c.board.ping_colours, "The ping isn't coloured.");
    l.on("Mark the best of each column", "", |c| &mut c.board.best);
    l.on("Mark the side that leads", "", |c| &mut c.board.leading);
    l.on("Explain headings and figures", "", |c| &mut c.board.tips).so(|c| c.general.tips, "Tooltips are turned off, under General.");
    l.on("Click a round for its damage report", "", |c| &mut c.board.review);
    l.on("Look careers up again during long matches", "", |c| &mut c.board.refresh).later();
    l.on("Compact scoreboard", "Lower rows.", |c| &mut c.board.compact);
    l.part(Part::Columns);
    l.on("Fill the width", "What a hidden column leaves free goes to the others.", |c| &mut c.columns.fit);
    l.on("Kills, deaths and assists in one column", "", |c| &mut c.columns.kda_one);
    l.on("Opening kills and deaths in one column", "", |c| &mut c.columns.entries_one);
}

fn app(l: &mut List) {
    l.part(Part::App);
    l.on("Show the application overlay", "Its key is under Hotkeys.", APP_ON);
    l.head("What it opens on");
    pick!(l, "Page", "", Page, |c| c.app.page);
    l.on("Live Match while a match is on", "", |c| &mut c.app.live_first);
    l.on("The page you had open last", "", |c| &mut c.app.last_page);
    l.on("Home when no match is on", "", |c| &mut c.app.home_idle).later();
    l.head("What it remembers");
    l.on("The profile you looked at", "", |c| &mut c.app.keep_profile);
    l.on("Playlist and filters", "", |c| &mut c.app.keep_filters);
    l.on("How far you had scrolled", "", |c| &mut c.app.keep_scroll);
    l.on("The way back", "", |c| &mut c.app.keep_history);
    l.on("Its size", "", |c| &mut c.app.keep_size);
    l.on("Its place", "Off, it opens in the middle every time.", |c| &mut c.app.keep_spot);
    l.head("The window");
    l.number("Width", "At a screen 1080 high.", |c| &mut c.app.wide, [900.0, 1880.0, 10.0], "px");
    l.number("Height", "At a screen 1080 high.", |c| &mut c.app.high, [560.0, 1060.0, 5.0], "px");
    l.on("Hold its place", "It can't be dragged.", |c| &mut c.app.lock_spot);
    l.on("Hold its size", "It can't be resized.", |c| &mut c.app.lock_size);
    l.on("Darken the game behind it", "", |c| &mut c.app.dim);
    l.share("How dark", "", |c| &mut c.app.dim_by, [0.1, 0.85]).so(|c| c.app.dim, "The game isn't darkened.");
    l.head("What closes it");
    l.on("Escape", "", |c| &mut c.app.esc);
    l.on("A click beside it", "", |c| &mut c.app.outside);
    l.on("Another program coming to the front", "", |c| &mut c.app.unfocused);
    l.on("The action phase beginning", "", |c| &mut c.app.action);
    l.head("The bars at the top");
    l.on("Search", "", |c| &mut c.app.search);
    l.on("Remember what you searched for", "", |c| &mut c.app.recents).so(|c| c.app.search, "The search is turned off.");
    l.number("How many searches", "", |c| &mut c.app.recents_most, [1.0, 20.0, 1.0], "").so(|c| c.app.search && c.app.recents, "Searches aren't remembered.").later();
    l.on("Back and forward", "", |c| &mut c.app.nav);
    l.on("Refresh", "", |c| &mut c.app.refresh);
    l.on("Version", "", |c| &mut c.app.version);
    l.on("Whether Padloom reaches its server", "", |c| &mut c.app.status);
    l.on("Notifications", "", |c| &mut c.app.bell);
    l.on("Account", "", |c| &mut c.app.account);
    l.on("Discord", "", |c| &mut c.app.discord);
    l.on("Report a bug", "", |c| &mut c.app.support);
    l.head("Moving and refreshing");
    l.on("Fade between pages", "", |c| &mut c.app.page_motion).so(|c| c.moves(), "Animations are turned off, under Appearance.");
    l.on("Let charts grow in", "", |c| &mut c.app.chart_motion).so(|c| c.moves(), "Animations are turned off, under Appearance.");
    l.on("Look the open profile up again after a match", "When it is of somebody who played in it. stats.cc has a match about two minutes after it ended.", |c| &mut c.app.fresh);
    l.on("Rest while it is closed", "Nothing is looked up for it until it is opened again. Off, the page you left is kept up to date while Siege runs.", |c| &mut c.app.idle);
    l.head("Leaderboards");
    pick!(l, "Leaderboard to open", "", BoardKind, |c| c.app.boards);
    pick!(l, "Players on", "", BoardOf, |c| c.app.boards_platform);
}

fn live(l: &mut List) {
    l.part(Part::Live);
    l.on("Show the Live Match page", "", |c| &mut c.live.on);
    const OFF: &str = "The Live Match page is turned off.";
    pick!(l, "Opens on", "", BoardTab, |c| c.live.tab).so(|c| c.live.on, OFF);
    l.on("Go there when a match begins", "Only while the application overlay is open.", |c| &mut c.live.goto).so(|c| c.live.on, OFF);
    l.on("Mark the tab while a match is on", "", |c| &mut c.live.mark).so(|c| c.live.on, OFF);
    l.on("How the match stands", "", |c| &mut c.live.status).so(|c| c.live.on, OFF);
    l.on("Matches with the players before", "", |c| &mut c.live.met).so(|c| c.live.on, OFF);
    l.on("Team averages", "", |c| &mut c.live.averages).so(|c| c.live.on, OFF);
    l.on("Match ID", "", |c| &mut c.live.id).so(|c| c.live.on, OFF);
    l.on("Damage reports of the rounds", "", |c| &mut c.live.report).so(|c| c.live.on, OFF);
    l.on("Final result of a finished match", "", |c| &mut c.live.done).so(|c| c.live.on, OFF);
    l.on("Keep the last match until the next one", "", |c| &mut c.live.keep).so(|c| c.live.on, OFF);
    l.part(Part::Rounds);
    l.on("Show how each round went", "", |c| &mut c.rounds.on);
    const NONE: &str = "The rounds are turned off.";
    l.head("Signs");
    l.on("Signs for how a round was won", "Off, a round shows only which side took it.", |c| &mut c.rounds.wins).so(|c| c.rounds.on, NONE);
    l.on("Everybody eliminated", "", |c| &mut c.rounds.kills).so(|c| c.rounds.on && c.rounds.wins, "The signs are turned off.");
    l.on("Time ran out", "", |c| &mut c.rounds.time).so(|c| c.rounds.on && c.rounds.wins, "The signs are turned off.");
    l.on("Objective", "", |c| &mut c.rounds.goal).so(|c| c.rounds.on && c.rounds.wins, "The signs are turned off.");
    l.on("Rounds still to come", "", |c| &mut c.rounds.future).so(|c| c.rounds.on, NONE);
    l.on("Rounds that could win the match", "The gold diamonds.", |c| &mut c.rounds.gold).so(|c| c.rounds.on && c.rounds.future, "The rounds to come are turned off.");
    l.on("Frame the round being played", "", |c| &mut c.rounds.current).so(|c| c.rounds.on, NONE);
    l.on("Frame the round you look back at", "", |c| &mut c.rounds.lit).so(|c| c.rounds.on, NONE);
    l.on("Attack and defence", "", |c| &mut c.rounds.sides).so(|c| c.rounds.on, NONE);
    l.on("Where the sides change", "", |c| &mut c.rounds.switch).so(|c| c.rounds.on, NONE);
    l.on("Overtime", "", |c| &mut c.rounds.overtime).so(|c| c.rounds.on, NONE);
    l.on("Match point", "", |c| &mut c.rounds.point).so(|c| c.rounds.on, NONE);
    l.on("Explain a round when pointed at", "", |c| &mut c.rounds.tips).so(|c| c.rounds.on && c.general.tips, "The rounds or tooltips are turned off.");
    l.head("Look");
    l.share("Size of the signs", "", |c| &mut c.rounds.size, [0.7, 1.3]).so(|c| c.rounds.on, NONE);
    l.share("Distance between rounds", "", |c| &mut c.rounds.gap, [0.7, 1.15]).so(|c| c.rounds.on, NONE);
    l.colour("Colour of match-winning rounds", "", |c| &mut c.rounds.gold_colour).so(|c| c.rounds.on, NONE);
    l.colour("Frame of the round being played", "", |c| &mut c.rounds.current_colour).so(|c| c.rounds.on, NONE);
}

fn people(l: &mut List) {
    l.part(Part::People);
    pick!(l, "Platform to search on", "", Platform, |c| c.people.platform);
    pick!(l, "Page a profile opens on", "", ProfileTab, |c| c.people.tab);
    // The first of them is about a match that is being played.
    l.put("Playlist of the statistics", "", Kind::Pick(|c| c.people.playlist.place().saturating_sub(1), |c, n| c.people.playlist = Playlist::at(n + 1), &Playlist::NAMES[1..]));
    pick!(l, "How far back they go", "", Range, |c| c.people.range);
    l.on("Colours that owners gave their profiles", "", |c| &mut c.people.accents);
    l.on("Banners that owners gave their profiles", "", |c| &mut c.people.banners);
    l.head("Overlay Presence");
    const OFF: &str = "The Padloom logos are turned off.";
    l.on("Show who is using Padloom", "The Padloom logo beside players in your match who have it open right now and share that.", |c| &mut c.presence.on);
    pick!(l, "Share that I am using Padloom", "Players in your match who use Padloom see the logo beside your name. It needs a claimed profile. Nothing else about you is sent to them.", Share, |c| c.presence.share);
    l.on("Teammates", "", |c| &mut c.presence.mates).so(|c| c.presence.on, OFF);
    l.on("Opponents", "", |c| &mut c.presence.foes).so(|c| c.presence.on, OFF);
    l.on("Yourself", "", |c| &mut c.presence.own).so(|c| c.presence.on, OFF);
    l.on("On the Career page", "", |c| &mut c.presence.career).so(|c| c.presence.on, OFF).later();
    l.on("On the Scoreboard page", "", |c| &mut c.presence.play).so(|c| c.presence.on, OFF).later();
    l.on("In Live Match", "", |c| &mut c.presence.live).so(|c| c.presence.on, OFF).later();
    l.on("In the damage report", "", |c| &mut c.presence.report).so(|c| c.presence.on, OFF).later();
    l.on("Tooltip of the logo", "", |c| &mut c.presence.tips).so(|c| c.presence.on && c.general.tips, "The logos or tooltips are turned off.").later();
    l.number("Size of the logo", "", |c| &mut c.presence.size, [12.0, 30.0, 1.0], "px").so(|c| c.presence.on, OFF);
    l.on("Glow", "", |c| &mut c.presence.glow).so(|c| c.presence.on, OFF);
    l.share("How strong it glows", "", |c| &mut c.presence.glow_by, [0.1, 1.0]).so(|c| c.presence.on && c.presence.glow, "The glow is turned off.").later();
    l.number("How far it glows", "", |c| &mut c.presence.glow_wide, [1.0, 10.0, 0.5], "px").so(|c| c.presence.on && c.presence.glow, "The glow is turned off.").later();
    l.on("Let the glow breathe", "", |c| &mut c.presence.breathe).so(|c| c.presence.on && c.presence.glow && c.moves(), "The glow or animations are turned off.").later();
    l.share("How fast it breathes", "", |c| &mut c.presence.breathe_speed, [0.4, 2.0]).so(|c| c.presence.on && c.presence.glow && c.presence.breathe, "The glow doesn't breathe.").later();
    l.on("Hide the logos in streamer mode", "", |c| &mut c.presence.streamer_hide).so(|c| c.presence.on, OFF).later();
    l.on("Stop sharing in streamer mode", "", |c| &mut c.presence.streamer_stop).later();
}

fn looks(l: &mut List) {
    l.part(Part::Looks);
    l.on("One look for all three", "The scoreboard and the application overlay take the damage report's.", |c| &mut c.looks.linked);
    const LINKED: &str = "It has the damage report's look.";
    macro_rules! look {
        ($head:expr, $of:ident, $so:expr) => {
            l.head($head);
            l.share("Scale", "", |c| &mut c.looks.$of.scale, [0.6, 1.6]).so($so, LINKED);
            l.share("Size of the letters", "", |c| &mut c.looks.$of.letters, [0.85, 1.3]).so($so, LINKED);
            l.on("Heavier letters", "", |c| &mut c.looks.$of.bold).so($so, LINKED).later();
            l.share("Background", "How solid it is.", |c| &mut c.looks.$of.back, [0.4, 1.0]).so($so, LINKED);
            l.share("Headings and bars", "How solid they are.", |c| &mut c.looks.$of.head, [0.3, 1.0]).so($so, LINKED).later();
            l.share("Tooltips", "How solid they are.", |c| &mut c.looks.$of.tip, [0.6, 1.0]).so($so, LINKED).later();
            l.share("Border", "How strong it is.", |c| &mut c.looks.$of.border, [0.0, 1.0]).so($so, LINKED).later();
            l.number("Width of the border", "", |c| &mut c.looks.$of.line, [0.5, 3.0, 0.5], "px").so($so, LINKED).later();
            l.number("Rounding of the corners", "", |c| &mut c.looks.$of.round, [0.0, 16.0, 1.0], "px").so($so, LINKED).later();
            l.on("Shadow", "", |c| &mut c.looks.$of.shadow).so($so, LINKED).later();
        };
        (panel $head:expr, $of:ident, $so:expr) => {
            look!($head, $of, $so);
            l.share("Panels that open beside it", "How solid they are.", |c| &mut c.looks.$of.panel, [0.6, 1.0]).so($so, LINKED).later();
            l.share("Height of the rows", "", |c| &mut c.looks.$of.rows, [0.8, 1.3]).so($so, LINKED).later();
            l.number("Distance between rows", "", |c| &mut c.looks.$of.gap, [0.0, 8.0, 1.0], "px").so($so, LINKED).later();
            l.share("Operator pictures", "", |c| &mut c.looks.$of.icons, [0.7, 1.25]).so($so, LINKED).later();
            l.share("Rank badges", "", |c| &mut c.looks.$of.badges, [0.7, 1.25]).so($so, LINKED).later();
            l.share("Gun pictures", "", |c| &mut c.looks.$of.guns, [0.7, 1.25]).so($so, LINKED).later();
        };
    }
    look!(panel "Damage report", report, |_| true);
    l.number("Width of the damage report", "", |c| &mut c.looks.report_wide, [330.0, 460.0, 2.0], "px");
    look!(panel "Scoreboard", board, |c| !c.looks.linked);
    look!("Application overlay", app, |c| !c.looks.linked);
    l.head("Colours");
    pick!(l, "Letters", "", Letters, |c| c.looks.font);
    pick!(l, "Colour blindness", "Team colours that can be told apart.", Blind, |c| c.looks.blind);
    l.colour("Your team", "", |c| &mut c.looks.blue).so(|c| c.looks.blind == Blind::None, "Colour blindness sets the team colours.");
    l.colour("The other team", "", |c| &mut c.looks.red).so(|c| c.looks.blind == Blind::None, "Colour blindness sets the team colours.");
    l.colour("Main text", "", |c| &mut c.looks.text);
    l.colour("Smaller text", "", |c| &mut c.looks.soft);
    l.colour("Your own row", "", |c| &mut c.looks.you);
    l.colour("Selected tab", "", |c| &mut c.looks.accent);
    l.colour("First party", "", |c| &mut c.looks.party[0]).later();
    l.colour("Second party", "", |c| &mut c.looks.party[1]).later();
    l.colour("Third party", "", |c| &mut c.looks.party[2]).later();
    l.colour("Fourth party", "", |c| &mut c.looks.party[3]).later();
    l.share("Highlight under the pointer", "", |c| &mut c.looks.hover, [0.3, 2.0]).later();
    l.on("High contrast", "Black behind, white in front, and stronger lines.", |c| &mut c.looks.contrast);
    l.head("Animations");
    l.on("Animations", "", |c| &mut c.looks.motion);
    l.number("How long they take", "", |c| &mut c.looks.motion_ms, [40.0, 400.0, 10.0], "ms").so(|c| c.moves(), "Nothing moves as it is.");
    l.on("Reduced motion", "Things appear and go without moving.", |c| &mut c.looks.reduced);
}

fn place(l: &mut List) {
    l.part(Part::Place);
    macro_rules! place {
        ($head:expr, $of:ident) => {
            l.head($head);
            pick!(l, "Position", "", Nine, |c| c.place.spots.$of.at);
            l.number("Moved across", "", |c| &mut c.place.spots.$of.x, [-1920.0, 1920.0, 1.0], "px").so(|c| c.place.spots.$of.at != Nine::Custom, "It stands where you put it.").later();
            l.number("Moved down", "", |c| &mut c.place.spots.$of.y, [-1080.0, 1080.0, 1.0], "px").so(|c| c.place.spots.$of.at != Nine::Custom, "It stands where you put it.").later();
            l.share("Across the screen", "", |c| &mut c.place.spots.$of.free[0], [0.0, 1.0]).so(|c| c.place.spots.$of.at == Nine::Custom, "Its position isn't Custom.").later();
            l.share("Down the screen", "", |c| &mut c.place.spots.$of.free[1], [0.0, 1.0]).so(|c| c.place.spots.$of.at == Nine::Custom, "Its position isn't Custom.").later();
            l.number("Distance from the edge", "", |c| &mut c.place.spots.$of.margin, [0.0, 120.0, 1.0], "px").so(|c| c.place.spots.$of.at != Nine::Custom, "It stands where you put it.").later();
        };
    }
    place!("Damage report", report);
    place!("Scoreboard", board);
    place!("Application overlay", app);
    l.head("Rules");
    l.on("Keep everything on the screen", "", |c| &mut c.place.inside);
    l.on("Grow with the screen", "Sizes are as if the screen were 1080 high, so that everything takes the same share of any screen.", |c| &mut c.place.adapt);
    l.on("Keep the report clear of the scoreboard", "It moves aside when both are up, as far as there is room.", |c| &mut c.place.apart).so(|c| !c.report.hide_for_board, "The report hides while the scoreboard is up.");
    l.on("A layout for each screen size", "", |c| &mut c.place.per_size).later();
    l.on("A layout for each monitor", "", |c| &mut c.place.per_monitor).later();
    l.head("While you arrange them");
    l.on("Snap to the edges", "", |c| &mut c.place.edges);
    l.on("Snap to the middle", "", |c| &mut c.place.middles);
    l.on("Snap to each other", "", |c| &mut c.place.others);
    l.number("How near to snap", "", |c| &mut c.place.snap, [2.0, 40.0, 1.0], "px").so(|c| c.place.edges || c.place.middles || c.place.others, "Nothing snaps.").later();
    l.on("Show guides", "", |c| &mut c.place.guides);
    l.on("Keep the shape of the application overlay", "Its width and height change together.", |c| &mut c.place.aspect).later();
}

fn keys(l: &mut List) {
    l.part(Part::Keys);
    l.key("Scoreboard", "", |c| &mut c.keys.board);
    pick!(l, "Scoreboard key", "Hold shows it while the key is down. Toggle opens and closes it.", Hold, |c| c.keys.board_way);
    l.key("Application overlay", "", |c| &mut c.keys.app);
    pick!(l, "Application overlay key", "", Hold, |c| c.keys.app_way);
    l.key("Damage report", "", |c| &mut c.keys.report);
    pick!(l, "Damage report key", "", Hold, |c| c.keys.report_way);
    l.head("All of them");
    l.key("Turn everything on or off", "", |c| &mut c.keys.all);
    l.key("Hide everything for now", "Press again to bring it back.", |c| &mut c.keys.away);
    l.key("Use the mouse on the panels", "For when the game has the pointer, as in a round. Press it again to go back to the game.", |c| &mut c.keys.mouse);
    l.key("Arrange the panels", "", |c| &mut c.keys.editor);
    l.key("Put the panels back in their places", "", |c| &mut c.keys.reset);
    l.key("Streamer mode", "", |c| &mut c.keys.streamer);
    l.head("On the scoreboard");
    l.key("Other page", "", |c| &mut c.keys.tab);
    l.key("Career", "", |c| &mut c.keys.career);
    l.key("Scoreboard page", "", |c| &mut c.keys.play);
    l.head("On the damage report");
    l.key("Next page", "", |c| &mut c.keys.view);
    l.key("Your Fights", "", |c| &mut c.keys.fights);
    l.key("Whole Lobby", "", |c| &mut c.keys.lobby);
    l.key("Round", "", |c| &mut c.keys.round);
    l.key("Round before", "", |c| &mut c.keys.earlier);
    l.key("Round after", "", |c| &mut c.keys.later);
    l.key("Latest round", "", |c| &mut c.keys.latest);
    l.key("Pin the fight you point at", "", |c| &mut c.keys.pin);
    l.key("Close the fight", "", |c| &mut c.keys.unpin);
    l.head("Pages of the application overlay");
    l.key("Home", "", |c| &mut c.keys.home);
    l.key("Leaderboards", "", |c| &mut c.keys.boards);
    l.key("My Profile", "", |c| &mut c.keys.mine);
    l.key("Live Match", "", |c| &mut c.keys.live);
    l.key("Player search", "", |c| &mut c.keys.search);
    l.key("Settings", "", |c| &mut c.keys.settings);
}

fn touch(l: &mut List) {
    l.part(Part::Touch);
    pick!(l, "The mouse reaches the panels", "At any other time it goes straight through them to the game. The application overlay always takes the mouse while it is open.", Reach, |c| c.touch.reach);
    l.number("Let go after", "Without a movement of the mouse. Zero is never.", |c| &mut c.touch.idle, [0.0, 60.0, 1.0], "s").so(|c| matches!(c.touch.reach, Reach::Free | Reach::Toggled), "It isn't switched on by a key.").later();
    l.on("Line around a panel the mouse can reach", "", |c| &mut c.touch.marker).so(|c| c.touch.reach != Reach::Never, "The mouse never reaches the panels.");
    l.head("Pointing");
    l.on("Open details by pointing", "Off, by clicking.", |c| &mut c.touch.hover);
    l.number("Wait before they open", "", |c| &mut c.touch.hover_ms, [0.0, 600.0, 10.0], "ms").so(|c| c.touch.hover, "Details open by clicking.");
    l.number("Wait before they close", "", |c| &mut c.touch.gone_ms, [0.0, 1000.0, 10.0], "ms").so(|c| c.touch.hover, "Details open by clicking.");
    l.number("Wait before a tooltip", "", |c| &mut c.touch.tip_ms, [0.0, 1000.0, 10.0], "ms").so(|c| c.general.tips, "Tooltips are turned off, under General.").later();
    l.number("Wait before a tooltip goes", "", |c| &mut c.touch.tip_gone_ms, [0.0, 600.0, 10.0], "ms").so(|c| c.general.tips, "Tooltips are turned off, under General.").later();
    l.on("Cross other lines on the way to the details", "Moving toward an open panel doesn't open another one.", |c| &mut c.touch.safe).so(|c| c.touch.hover, "Details open by clicking.");
    l.head("Clicking");
    l.on("Click to pin", "", |c| &mut c.touch.pin);
    l.on("A click elsewhere lets go", "", |c| &mut c.touch.outside).so(|c| c.touch.pin, "Nothing can be pinned.");
    l.on("Escape closes the innermost panel", "Only while the mouse can reach the panels. The game gets the key too.", |c| &mut c.touch.esc);
    l.head("Scrolling and dragging");
    l.on("Scroll with the wheel", "", |c| &mut c.touch.wheel);
    l.share("How far it scrolls", "", |c| &mut c.touch.wheel_speed, [0.3, 3.0]).so(|c| c.touch.wheel, "The wheel does nothing.").later();
    l.on("Drag the panels by their tops", "", |c| &mut c.touch.drag);
    l.on("Not during the action phase", "", |c| &mut c.touch.lock_play).so(|c| c.touch.drag, "The panels can't be dragged.");
    l.number("Move this far before it drags", "", |c| &mut c.touch.slack, [0.0, 20.0, 1.0], "px").so(|c| c.touch.drag, "The panels can't be dragged.").later();
    l.on("Close details when the action phase begins", "", |c| &mut c.touch.close_play);
}

fn hide(l: &mut List) {
    l.part(Part::Hide);
    l.on("Streamer mode", "Hides what is chosen below, on every panel, tooltip and page over the game. Padloom can't keep a recording from showing its panels.", |c| &mut c.hide.streamer);
    const OFF: &str = "Streamer mode is off.";
    l.head("Names");
    l.on("Your name", "", |c| &mut c.hide.you).so(|c| c.hide.streamer, OFF);
    l.on("Teammates' names", "", |c| &mut c.hide.mates).so(|c| c.hide.streamer, OFF);
    l.on("Opponents' names", "", |c| &mut c.hide.foes).so(|c| c.hide.streamer, OFF);
    l.on("Give each a name instead", "The same one everywhere: Player 1, Player 2 and so on. Off, the operator's name.", |c| &mut c.hide.aliases).so(|c| c.hide.streamer, OFF);
    l.head("About them");
    l.on("Ranks", "", |c| &mut c.hide.ranks).so(|c| c.hide.streamer, OFF);
    l.on("Careers and levels", "", |c| &mut c.hide.stats).so(|c| c.hide.streamer, OFF);
    l.on("Who plays together", "", |c| &mut c.hide.party).so(|c| c.hide.streamer, OFF);
    l.on("Matches with them before", "", |c| &mut c.hide.met).so(|c| c.hide.streamer, OFF);
    l.on("Match ID", "", |c| &mut c.hide.match_id).so(|c| c.hide.streamer, OFF);
    l.head("About you");
    l.on("Your profile page", "", |c| &mut c.hide.profile).so(|c| c.hide.streamer, OFF);
    l.on("Your Discord name and picture", "", |c| &mut c.hide.discord).so(|c| c.hide.streamer, OFF);
    l.on("Linked accounts and claims", "", |c| &mut c.hide.proof).so(|c| c.hide.streamer, OFF);
}

fn defuser(l: &mut List) {
    l.part(Part::Defuser);
    l.on("Warn when the defuser is dropped", "Only while you attack, and only about your own team's defuser.", DEFUSER_ON);
    l.number("Wait before warning", "How long it has to lie there first. Picked up before that, nothing shows.", |c| &mut c.defuser.wait, [0.0, 30.0, 1.0], "s");
    l.on("Hide when you are dead", "", |c| &mut c.defuser.hide_dead).so(|c| c.general.spectating, "Nothing shows while you spectate, under General.");
    l.head("How it shows");
    pick!(l, "Size", "", DropSize, |c| c.defuser.size);
    pick!(l, "Where it shows", "", DropAt, |c| c.defuser.place);
    l.number("Move to the right", "Below nothing, it moves to the left.", |c| &mut c.defuser.right, [-900.0, 900.0, 5.0], "px").later();
    l.number("Move up", "Below nothing, it moves down.", |c| &mut c.defuser.up, [-500.0, 500.0, 5.0], "px").later();
}

fn notes(l: &mut List) {
    l.part(Part::Notes);
    l.on("Show notifications", "Short notes over the game. A round's damage is never one of them: that is what the damage report is for.", |c| &mut c.notes.on);
    const OFF: &str = "Notifications are turned off.";
    l.head("About");
    l.on("A match found", "", |c| &mut c.notes.found).so(|c| c.notes.on, OFF);
    l.on("A match finished", "", |c| &mut c.notes.done).so(|c| c.notes.on, OFF);
    l.on("A profile looked up again", "", |c| &mut c.notes.fresh).so(|c| c.notes.on, OFF);
    l.on("A new rank", "", |c| &mut c.notes.rank).so(|c| c.notes.on, OFF);
    l.on("A new highest rank", "", |c| &mut c.notes.peak).so(|c| c.notes.on, OFF);
    l.on("A profile claimed", "", |c| &mut c.notes.proved).so(|c| c.notes.on, OFF);
    l.on("A claim that didn't work", "", |c| &mut c.notes.refused).so(|c| c.notes.on, OFF);
    l.on("A claim that has to be checked again", "", |c| &mut c.notes.stale).so(|c| c.notes.on, OFF);
    l.on("The connection lost", "", |c| &mut c.notes.lost).so(|c| c.notes.on, OFF);
    l.on("The connection back", "", |c| &mut c.notes.back).so(|c| c.notes.on, OFF);
    l.on("A new version of Padloom", "", |c| &mut c.notes.update).so(|c| c.notes.on, OFF);
    l.head("How they show");
    l.put("Position", "", Kind::Pick(|c| c.notes.at.place(), |c, n| c.notes.at = Nine::at(n), &Nine::NAMES[..9])).so(|c| c.notes.on, OFF);
    l.number("Time on screen", "", |c| &mut c.notes.stay, [2.0, 12.0, 0.5], "s").so(|c| c.notes.on, OFF);
    l.on("Sound", "", |c| &mut c.notes.sound).so(|c| c.notes.on, OFF);
    l.on("Not during the action phase", "", |c| &mut c.notes.mute_action).so(|c| c.notes.on, OFF);
    l.on("Not over the application overlay", "The bell there keeps them.", |c| &mut c.notes.mute_app).so(|c| c.notes.on, OFF);
}

fn speed(l: &mut List) {
    l.part(Part::Speed);
    l.head("Drawing");
    l.number("Pictures a second at most", "Only while something on a panel moves. A panel that stands still isn't drawn again.", |c| &mut c.speed.hz, [15.0, 144.0, 1.0], "");
    l.on("Slow down while nothing happens", "", |c| &mut c.speed.idle);
    l.on("Use as little as possible", "No animations, no shadows, and half the pictures a second.", |c| &mut c.speed.low);
    l.on("No animations during the action phase", "", |c| &mut c.speed.still).so(|c| c.moves(), "Nothing moves as it is.");
    l.head("Looking things up");
    l.number("Statistics stay fresh for", "", |c| &mut c.speed.stats_min, [2.0, 60.0, 1.0], "min");
    l.number("Players of a match stay fresh for", "", |c| &mut c.speed.players_min, [15.0, 480.0, 5.0], "min");
    l.number("Leaderboards stay fresh for", "", |c| &mut c.speed.boards_min, [5.0, 120.0, 5.0], "min");
}

/// Two keys that do the same thing twice, by the names of what they do.
pub fn clashes(c: &Cfg) -> Vec<(&'static str, &'static str, String)> {
    let mut c = c.clone();
    let set: Vec<(&'static str, Hotkey)> = all().iter().filter_map(|s| if let Kind::Key(of) = s.kind { of(&mut c).clone().map(|k| (s.name, k)) } else { None }).collect();
    let mut found = Vec::new();
    for (n, a) in set.iter().enumerate() {
        for b in &set[n + 1..] {
            if a.1 == b.1 {
                found.push((a.0, b.0, a.1.label()));
            }
        }
    }
    found
}

/// The settings whose name, help, heading or section has every word of a search in it. `say`
/// turns a text into the player's language.
pub fn find<'a>(words: &str, say: &dyn Fn(&'static str) -> &'static str) -> Vec<&'a Setting> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let hay = |s: &Setting| [s.name, s.about, s.under, Part::NAMES[s.part.place()]].iter().flat_map(|t| [t.to_lowercase(), say(t).to_lowercase()]).collect::<Vec<_>>().join("\n");
    let mut found: Vec<&Setting> = all().iter().filter(|s| words.iter().all(|w| hay(s).contains(w.as_str()))).collect();
    // What is called so comes first, then what has it in its name, then what only mentions it.
    let whole = words.join(" ");
    let names = |s: &Setting| [s.name.to_lowercase(), say(s.name).to_lowercase()];
    found.sort_by_key(|s| (!names(s).iter().any(|n| n.starts_with(&whole)), !words.iter().all(|w| names(s).iter().any(|n| n.contains(w.as_str())))));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_can_be_changed_and_put_back() {
        let first = Cfg::default();
        for s in all() {
            let mut c = first.clone();
            assert!(s.untouched(&c, &first), "{}", s.name);
            let mut kinds = 0;
            match s.kind {
                Kind::Switch(of) => *of(&mut c) ^= true,
                Kind::Number(of, [from, to, step], _) => {
                    assert!(from < to && step > 0.0 && (from..=to).contains(of(&mut c)), "{}", s.name);
                    *of(&mut c) = if *of(&mut c) > from { from } else { to };
                }
                Kind::Share(of, [from, to]) => {
                    assert!(from < to && (from..=to).contains(of(&mut c)), "{}", s.name);
                    *of(&mut c) = if *of(&mut c) > from { from } else { to };
                }
                Kind::Pick(get, set, names) => {
                    for n in 0..names.len() {
                        set(&mut c, n);
                        assert_eq!(get(&c), n, "{}", s.name);
                    }
                    kinds = names.len();
                    set(&mut c, if get(&first) == 0 { 1 } else { 0 });
                }
                Kind::Colour(of) => *of(&mut c) = [1, 2, 3],
                Kind::Key(of) => *of(&mut c) = Some(Hotkey { mods: vec![], input: crate::scripts::HotInput::Key(0x7B) }),
            }
            assert!(kinds != 1 && !s.untouched(&c, &first) && c != first, "{}", s.name);
            // It is still so after being written down and read again.
            assert_eq!(read(&serde_json::to_value(&c).unwrap()), c, "{}", s.name);
            s.reset(&mut c, &first);
            assert_eq!(c, first, "{}", s.name);
        }
    }

    /// Everything in the settings but what isn't one by itself is on the page.
    #[test]
    fn no_setting_is_left_off_the_page() {
        let elsewhere = ["version", "moved", "active", "saved", "general.monitor", "board.sort", "board.sort_up", "columns.career", "columns.play", "app.last", "app.searched", "place.own", "looks.party",
            // The application has no rows, panels or guns of its own for these to change.
            "looks.app.badges", "looks.app.gap", "looks.app.guns", "looks.app.icons", "looks.app.panel", "looks.app.rows"];
        let mut left: Vec<String> = Vec::new();
        let first = serde_json::to_value(Cfg::default()).unwrap();
        let mut touched = first.clone();
        for s in all() {
            let mut c = Cfg::default();
            match s.kind {
                Kind::Switch(of) => *of(&mut c) ^= true,
                Kind::Number(of, [from, to, _], _) | Kind::Share(of, [from, to]) => *of(&mut c) = if *of(&mut c) > from { from } else { to },
                Kind::Pick(get, set, _) => set(&mut c, if get(&Cfg::default()) == 0 { 1 } else { 0 }),
                Kind::Colour(of) => *of(&mut c) = [1, 2, 3],
                Kind::Key(of) => *of(&mut c) = Some(Hotkey { mods: vec![], input: crate::scripts::HotInput::Key(0x7B) }),
            }
            merge(&mut touched, &serde_json::to_value(&c).unwrap(), &first);
        }
        same("", &touched, &first, &mut left);
        left.retain(|l| !elsewhere.contains(&l.as_str()) && !l.starts_with("looks.party") && !(l.starts_with("keys.") && l.ends_with(".mods")));
        assert!(left.is_empty(), "{left:?}");

        fn merge(into: &mut serde_json::Value, from: &serde_json::Value, first: &serde_json::Value) {
            match (into, from) {
                (serde_json::Value::Object(a), serde_json::Value::Object(b)) if first.is_object() => b.iter().for_each(|(k, v)| {
                    if let Some(a) = a.get_mut(k) {
                        merge(a, v, &first[k.as_str()]);
                    }
                }),
                (a, b) if b != first => *a = b.clone(),
                _ => {}
            }
        }
        fn same(at: &str, a: &serde_json::Value, b: &serde_json::Value, left: &mut Vec<String>) {
            match (a, b) {
                (serde_json::Value::Object(a), serde_json::Value::Object(b)) if !b.is_empty() => b.iter().for_each(|(k, v)| same(&if at.is_empty() { k.clone() } else { format!("{at}.{k}") }, &a[k], v, left)),
                (a, b) if a == b => left.push(at.to_string()),
                _ => {}
            }
        }
    }

    #[test]
    fn what_does_nothing_says_why() {
        let mut c = Cfg::default();
        let named = |part: Part, name: &str| all().iter().find(|s| s.part == part && s.name == name).unwrap();
        let time = named(Part::Report, "Time on screen");
        assert!(time.idle(&c).is_some());
        c.report.timer = true;
        assert_eq!(time.idle(&c), None);
        c.report.on = false;
        assert_eq!((time.idle(&c), named(Part::Report, "Show the damage report").idle(&c)), (Some("The damage report is turned off."), None));
        c.general.on = false;
        assert!(named(Part::Report, "Show the damage report").idle(&c).is_some());
    }

    #[test]
    fn settings_are_found_and_keys_that_clash_are_told() {
        let same = |t: &'static str| t;
        assert_eq!(find("streamer mode", &same)[0].name, "Streamer mode");
        assert!(find("body model", &same).len() > 3 && find("  ", &same).is_empty() && find("zzz", &same).is_empty());
        let mut c = Cfg::default();
        assert!(clashes(&c).is_empty());
        c.keys.live = c.keys.app.clone();
        assert_eq!(clashes(&c), [("Application overlay", "Live Match", "F2".to_string())]);
    }
}
