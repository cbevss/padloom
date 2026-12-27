//! The Tracker tab: Rainbow Six Siege stats from stats.cc, for you or any player you look up.
//! This file is the page round everything else: what it remembers, its tabs and which page is
//! drawn. The home is in `tracker_home`, a player's own page in `tracker_profile`, one match in
//! `tracker_match`, one operator or map in `tracker_details`, the players somebody met in
//! `tracker_met`, the leaderboard in `tracker_board`, finding and comparing players in
//! `tracker_people`, the tables of operators and maps in `tracker_tables`, the highest rank of
//! a player in `tracker_peak`, getting about in `tracker_nav`, what the pages are narrowed down
//! to in `tracker_filters`, stretches of time in `tracker_spans` and the sums over them in
//! `tracker_sums`, the charts in `tracker_charts`, the look in `tracker_look`.

use super::theme::{ghost_button, page_frame, rt, ts, tx};
use super::tracker_filters::{self as filters, Dating, Filters};
use super::tracker_look::*;
use super::tracker_nav::{Nav, Place};
use super::tracker_people::Finder;
use super::tracker_spans::{self as spans, Sorted, Span};
use super::veil;
use super::App;
use crate::lang::meant;
use crate::model::{Config, Player};
use crate::siege::cfg::{BoardKind, BoardOf, ProfileTab};
use crate::tracker::{self, Answer};
use eframe::egui;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum Tab {
    #[default]
    Home,
    Board,
    /// The claimed player's own page.
    Mine,
    /// The page of someone looked up.
    Player,
    /// Two players side by side.
    Versus,
    /// The match being played.
    Live,
    /// What is shown over the game, and how.
    Settings,
}

/// The tabs of a player's own page.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum Part {
    #[default]
    Home,
    Matches,
    Seasons,
    Encounters,
    Operators,
    Maps,
    /// The same account on other platforms.
    Linked,
}

/// One thing of a player's opened up, in place of the tab it was found on.
#[derive(Clone, Debug)]
pub(super) enum Detail {
    Match(String),
    Operator(String),
    Map(String),
    Encounter(Player),
}

/// What is chosen on the leaderboard.
#[derive(Clone, Default, Debug)]
pub(super) struct Board {
    /// The game mode, what the board is by, whose players (0 PC, 1 consoles, 2 everyone) and
    /// which region.
    pub mode: Option<String>,
    pub stat: Option<String>,
    pub platform: usize,
    pub region: Option<String>,
    /// None is the season being played.
    pub season: Option<String>,
    pub page: usize,
    /// Players with fewer matches are left out, on boards by a rate.
    pub least: usize,
    /// The page number being typed.
    pub jump: String,
    /// The place to light, once it was looked for.
    pub found: Option<usize>,
    /// The board the settings last had it open on.
    usual: Option<(BoardKind, BoardOf)>,
}

impl Board {
    /// Turns to the board the settings have it open on: the first time, and when they change.
    pub(super) fn settle(&mut self, kind: BoardKind, of: BoardOf) {
        let was = self.usual.replace((kind, of));
        if was.is_some_and(|w| w == (kind, of)) || was.is_none() && self.mode.is_some() {
            return;
        }
        let slug = match kind {
            BoardKind::Flex => "ranked",
            BoardKind::Solo => "ranked-solo",
            BoardKind::Legend => "legend-division",
        };
        *self = Board { mode: Some(slug.into()), platform: of.place(), usual: self.usual, ..Default::default() };
    }
}

/// What the page remembers while the app is open.
#[derive(Default)]
pub(super) struct Ui {
    pub(super) tab: Tab,
    /// The home's own tab: the overview, or the matches, operators or maps.
    pub(super) home: Part,
    /// The home is of this account of yours on another platform.
    pub(super) other: Option<Player>,
    /// Someone looked up, with a tab of their own beside yours.
    pub(super) viewing: Option<Player>,
    /// The two being compared.
    pub(super) versus: Option<[Player; 2]>,
    pub(super) versus_all: bool,
    pub(super) versus_queue: usize,
    /// Whether the search for who to compare with is open.
    pub(super) picking: bool,
    /// The search at the top, the one for a comparison and the one that asks who you are.
    pub(super) find: Finder,
    pub(super) pick: Finder,
    pub(super) claim: Finder,
    /// The sheet that claims a profile.
    pub(super) sheet: super::tracker_claim::Sheet,
    pub(super) board: Board,
    pub(super) seek: Option<super::tracker_board::Seek>,
    /// Which ranked queue a profile's cards and its chart are of, and how its ranks of old are shown.
    pub(super) queue: usize,
    pub(super) final_ranks: bool,
    pub(super) every_rank: bool,
    pub(super) tall_chart: bool,
    /// Which side the operators' chart shows while the table has both.
    pub(super) chart_side: usize,
    /// What the tables are sorted by.
    pub(super) operators: Sorted,
    pub(super) maps: Sorted,
    pub(super) met: Sorted,
    pub(super) hide_empty: bool,
    /// Whom the encounters list: 0 for everyone, 1 for those played with, 2 for those played against.
    pub(super) encounters: usize,
    /// The after-match card was asked for, to see it.
    pub(super) preview: bool,
    /// Whose page was last drawn, and what was chosen on it: starts again with another player.
    pub(super) shown: Option<Player>,
    pub(super) here: Here,
    /// What the settings last had a page begin with.
    usual: Option<Filters>,
    /// Where something pressed while the page is drawn leads to, once it is drawn.
    pub(super) next: Option<Place>,
    pub(super) nav: Nav,
    /// The page of the match being played, while it was opened at all.
    pub(super) live: Option<Box<super::tracker_live::Live>>,
    /// Dev aid: a snapshot has been posed.
    posed: bool,
}

/// What is chosen on one player's page.
#[derive(Clone, Default, Debug)]
pub(super) struct Here {
    pub(super) part: Part,
    /// What is opened up in place of the tab.
    pub(super) detail: Option<Detail>,
    /// What all of it is narrowed down to, whichever tab is open.
    pub(super) filters: Filters,
    /// Dates of one's own are being chosen.
    pub(super) dating: Option<Dating>,
    /// How many pages of older matches have been asked for.
    pub(super) older: usize,
    /// The season the season table has open.
    pub(super) season: Option<String>,
    /// What is typed to find a map, or someone among the encounters.
    pub(super) map_query: String,
    pub(super) met_query: String,
    /// The round of the open match whose kills are listed.
    pub(super) round: Option<usize>,
    /// Unclaiming was pressed once, and waits to be confirmed.
    pub(super) letting_go: bool,
    /// The playlist is the settings' and not chosen here: with nothing in it, it is all of them.
    pub(super) usual: bool,
}

impl Here {
    /// A player's page as it opens, with what the settings have it begin with.
    pub(super) fn fresh() -> Here {
        let people = &crate::siege::now().people;
        Here { part: Part::opening(), filters: Filters::usual(people), usual: true, ..Default::default() }
    }
}

impl Part {
    /// The tab a profile opens on.
    pub(super) fn opening() -> Part {
        Part::of(crate::siege::now().people.tab)
    }

    fn of(tab: ProfileTab) -> Part {
        match tab {
            ProfileTab::Overview => Part::Home,
            ProfileTab::Matches => Part::Matches,
            ProfileTab::Seasons => Part::Seasons,
            ProfileTab::Encounters => Part::Encounters,
            ProfileTab::Operators => Part::Operators,
            ProfileTab::Maps => Part::Maps,
        }
    }
}

impl Ui {
    /// Turns to a player's page: your own when it is you. What was chosen on another's is not
    /// carried over.
    pub(super) fn turn_to(&mut self, cfg: &mut Config, p: Player) {
        if !self.shown.as_ref().is_some_and(|s| s.is(&p)) {
            self.here = Here::fresh();
            self.shown = Some(p.clone());
        }
        self.picking = false;
        if cfg.tracker.me().is_some_and(|me| me.is(&p)) {
            self.tab = Tab::Mine;
        } else {
            if self.viewing.as_ref() != Some(&p) {
                cfg.tracker.looked_at(&p);
            }
            self.viewing = Some(p);
            self.tab = Tab::Player;
        }
    }

    /// Opens a player's page from its start.
    pub(super) fn show(&mut self, cfg: &mut Config, p: Player) {
        self.shown = None;
        self.find.done();
        self.go(cfg, Place::page_of(p));
    }

    /// Sets two players side by side.
    pub(super) fn compare(&mut self, a: Player, b: Player) {
        if a.is(&b) {
            return;
        }
        self.versus = Some([a, b]);
        self.picking = false;
        self.pick.done();
        self.find.done();
        self.tab = Tab::Versus;
    }

    pub(super) fn stop_comparing(&mut self) {
        self.versus = None;
        self.picking = false;
        self.tab = if self.viewing.is_some() { Tab::Player } else { Tab::Mine };
    }

    /// Whether there is anything behind the open tab.
    fn there(&self, me: bool) -> bool {
        match self.tab {
            Tab::Mine => me,
            Tab::Player => self.viewing.is_some(),
            Tab::Versus => self.versus.is_some(),
            _ => true,
        }
    }
}

pub(super) const PLATFORMS: [(&str, &str); 3] = [("pc", "PC"), ("playstation", "PlayStation"), ("xbox", "Xbox")];

/// Whether Siege is on this PC, so the tab is worth showing. Looked up once.
pub(super) fn siege_installed() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| crate::games::installed().iter().any(|g| g.name.to_lowercase().contains("rainbow six")))
}

/// What an answer is doing, said in place of it, with a way on when it went wrong. True when
/// there is something to show.
pub(super) fn waiting(ui: &mut egui::Ui, answer: &Answer) -> bool {
    match answer {
        Answer::Ready(_) => true,
        Answer::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(rt("Asking stats.cc").size(12.5).color(muted()));
            });
            false
        }
        Answer::Problem(why) => {
            if dead_end(ui, why.clone(), gold(), "Try again") {
                tracker::retry();
            }
            false
        }
    }
}

/// A mode's name as a player knows it: its playlist, and the mode when the lists have it.
pub(super) fn mode_label(config: Option<&Value>, mode: &str) -> (String, String) {
    match config.and_then(|c| c["modes"][mode]["playlist"].as_str()) {
        Some(playlist) => (tracker::name(config, "playlists", playlist), tracker::name(config, "modes", mode)),
        None => (tracker::name(config, "modes", mode.rsplit('_').next().unwrap_or(mode)), String::new()),
    }
}

/// How far through a rank a player is: the share, the points still to go, and the next rank.
pub(super) fn progress<'a>(config: Option<&'a Value>, season: &str, rank: &str, points: f64) -> Option<(f64, f64, &'a str)> {
    let config = config?;
    let list = config["seasons"][season]["ranks"].as_array()?;
    let next = list.get(list.iter().position(|r| r.as_str() == Some(rank))? + 1)?.as_str()?;
    let (lo, hi) = (config["ranks"][rank]["min_points"].as_f64()?, config["ranks"][rank]["max_points"].as_f64()?);
    (hi > lo && next != "legend-division" && points >= lo).then(|| (((points - lo) / (hi + 1.0 - lo)).clamp(0.0, 1.0), (hi + 1.0 - points).max(0.0), next))
}

/// A stretch of time in hours and minutes.
pub(super) fn hours(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round();
    // Of hundreds of hours, nobody counts the minutes.
    if minutes >= 6000.0 {
        return tf!("{} h", num((minutes / 60.0).round()));
    }
    if minutes >= 60.0 { tf!("{} h {} min", num((minutes / 60.0).floor()), num(minutes % 60.0)) } else { tf!("{} min", num(minutes)) }
}

/// What the overview's blocks are all about: the player, the season and playlist chosen.
pub(super) struct Seen<'a> {
    pub(super) config: Option<&'a Value>,
    pub(super) profile: &'a Value,
    pub(super) id: &'a str,
    pub(super) season: String,
    pub(super) playlist: Option<String>,
    pub(super) when: (u8, u8),
    /// Each ranked playlist's own record for the season.
    pub(super) ranks: [(&'static str, &'a Value); 3],
    pub(super) totals: tracker::Totals,
    /// The same for the season before, when there was one.
    pub(super) before: Option<tracker::Totals>,
}

/// Whose ranked players to set someone among: the lists keep PC and the consoles apart.
pub(super) fn crowd_path(platform: &str, playlist: &str) -> String {
    format!("/distribution/ranks?platform={}&playlist={playlist}", match platform { "pc" | "all" => platform, _ => "console" })
}

/// Of a season's three queues, the one the player stands highest in: its record and playlist.
pub(super) fn best_queue<'a>(profile: &'a Value, season: &str) -> Option<(&'a Value, &'static str)> {
    [("ranked_season_records", "ranked"), ("ranked_solo_season_records", "ranked-solo"), ("legend_season_records", "legend-division")]
        .iter()
        .map(|(k, playlist)| (&profile[*k][season], *playlist))
        .filter(|(r, _)| r["rank"].is_string())
        .max_by(|a, b| tracker::n(&a.0["rank_points"]).total_cmp(&tracker::n(&b.0["rank_points"])))
}

/// Where the relay has a player's operators or maps, for a season, a playlist and a map. The
/// same question is always written the same way, so its answer is asked for once.
pub(super) fn part_path(id: &str, part: &str, season: Option<&str>, playlist: Option<&str>, map: Option<&str>) -> String {
    let asked: Vec<String> = [("map", map), ("playlist", playlist), ("season", season)].into_iter().filter_map(|(k, v)| v.filter(|v| !v.is_empty()).map(|v| format!("{k}={v}"))).collect();
    format!("/profile/{id}/{part}{}{}", if asked.is_empty() { "" } else { "?" }, asked.join("&"))
}

/// Who a player has met: the relay's address for it, one for each kind.
pub(super) fn encounters_path(id: &str, kind: &str) -> String {
    let only = if kind.is_empty() { String::new() } else { format!("&type={kind}") };
    format!("/profile/{id}/encounters?limit=40{only}")
}

/// A playlist's name. Since ranked was split in two, its first half goes by a name of its own.
pub(super) fn playlist_name(config: Option<&Value>, slug: &str) -> String {
    if slug == "ranked" && config.is_some_and(|c| c["playlists"]["ranked-solo"].is_object()) { crate::ranks::Playlist::RankedFlex.name().to_string() } else { tracker::name(config, "playlists", slug) }
}

/// One of the choices over a page.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pick {
    /// The season, with every one of them together to choose as well or not.
    Season(bool),
    Playlist,
    Map,
    Outcome,
    Side,
    Role,
    /// Which of the account's platforms the home is of.
    Platform,
    /// The stretch of time, with the one that is on while none is chosen.
    Span(Span),
}

impl Pick {
    /// About how much room it takes.
    fn wide(self) -> f32 {
        match self {
            Pick::Season(_) => 186.0,
            Pick::Playlist => 156.0,
            Pick::Map => 146.0,
            Pick::Role => 140.0,
            Pick::Outcome => 190.0,
            Pick::Side => 250.0,
            Pick::Platform => 128.0,
            Pick::Span(_) => 160.0,
        }
    }
}

impl App {
    /// The Tracker tab in the main window.
    pub(super) fn tracker_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        // Dev aid: a snapshot poses as a player; what is set for it is put back at the end, so
        // nothing of the pose is ever saved.
        let real = self.snapshot.is_some().then(|| cfg.tracker.clone());
        if real.is_some() {
            self.tracker_pose(cfg);
        }
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            dress(ui);
            self.tracker_top(ui, cfg);
            ui.add_space(8.0);
            // The tabs stay where they are while the page under them scrolls.
            self.tracker_tabs(ui, cfg);
            self.tracker_body(ui, ctx, cfg);
        });
        if let Some(real) = real {
            cfg.tracker = real;
        }
    }

    /// The tracker's tabs: the home, the leaderboard, your own page and whoever else is open.
    pub(super) fn tracker_tabs(&mut self, ui: &mut egui::Ui, cfg: &Config) {
        let t = &mut self.tracker;
        let mut names = vec![(Tab::Home, ts(meant("Home", "Home page")), Glyph::Home), (Tab::Board, ts("Leaderboard"), Glyph::Bars)];
        let me = cfg.tracker.me().is_some();
        if me {
            names.push((Tab::Mine, ts("My Profile"), Glyph::Person));
        }
        if let Some(p) = &t.viewing {
            names.push((Tab::Player, p.username.clone(), Glyph::Person));
        }
        if t.versus.is_some() {
            names.push((Tab::Versus, ts("Compare"), Glyph::Versus));
        }
        if cfg.siege.live.on || t.tab == Tab::Live {
            names.push((Tab::Live, ts("Live Match"), Glyph::Live));
        }
        names.push((Tab::Settings, ts("Settings"), Glyph::Gear));
        if !t.there(me) {
            t.tab = Tab::Home;
        }
        // Pressing the tab of a page leads out of whatever was opened up on it.
        if tabs(ui, &mut t.tab, &names) {
            t.here.detail = None;
        }
    }

    /// Everything under the tabs, in whatever room it is given. It takes the keys that go back
    /// and forward, keeps the way back, and comes back to where it was scrolled.
    pub(super) fn tracker_body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config) {
        self.tracker.nav_keys(ctx, cfg);
        let old = tracker::aged(&self.tracker.nav.asked);
        tracker::begin(ctx);
        let config = tracker::get(ctx, "/config");
        let config = config.ready().cloned();
        let config = config.as_ref();
        let me = cfg.tracker.me();
        let t = &mut self.tracker;
        if !t.there(me.is_some()) {
            t.tab = Tab::Home;
        }
        // Another choice in the settings holds for the page that is open as well.
        let usual = Filters::usual(&crate::siege::now().people);
        if t.usual.as_ref().is_some_and(|u| *u != usual) {
            (t.here.filters, t.here.usual, t.here.older) = (usual.clone(), true, 0);
        }
        t.usual = Some(usual);
        t.other = t.other.take().filter(|o| me.as_ref().is_some_and(|me| !me.is(o)));
        let who = match t.tab {
            Tab::Home => t.other.clone().or_else(|| me.clone()),
            Tab::Mine => me.clone(),
            Tab::Player => t.viewing.clone(),
            _ => None,
        };
        // What was chosen on one player's page is not carried over to another's.
        if let Some(p) = &who {
            if !t.shown.as_ref().is_some_and(|s| s.is(p)) {
                t.here = Here::fresh();
                t.picking = false;
            }
            t.shown = Some(p.clone());
        }
        let place = t.place(me.as_ref());
        t.nav.note(place, &t.here, &t.board);

        // The match and the settings fill the page themselves, and scroll what of it is theirs.
        let own = match self.tracker.tab {
            Tab::Live => {
                self.tracker_live(ui, ctx, cfg);
                true
            }
            Tab::Settings => {
                ui.add_space(GAP);
                self.siege_settings(ui, cfg);
                true
            }
            _ => false,
        };
        let at = if own { (0.0, 0.0, false) } else { Ui::scroll(ui, self.tracker.wanted(), |ui| {
            ui.add_space(GAP);
            if let Some((age, why)) = &old {
                aged(ui, *age, why);
            }
            let kept = match self.tracker.tab {
                Tab::Home | Tab::Mine | Tab::Player => self.kept_back(ui, who.as_ref(), me.as_ref()),
                Tab::Versus => self.kept_back(ui, None, None),
                _ => false,
            };
            match self.tracker.tab {
                _ if kept => {}
                Tab::Board => self.tracker_board(ui, ctx, config, me.as_ref()),
                Tab::Versus => self.tracker_versus(ui, ctx, cfg, config),
                Tab::Live | Tab::Settings => {}
                Tab::Home | Tab::Mine | Tab::Player => match &who {
                    Some(who) => self.tracker_one(ui, ctx, cfg, config, who, me.as_ref()),
                    None => self.tracker_who(ui, ctx, cfg, config),
                },
            }
            if kept {
                return;
            }
            ui.add_space(4.0);
            note(ui, "Rainbow Six Siege stats for you or any player: seasons, finished matches, operators and maps. stats.cc has a match a minute or two after it ends, not while it is played.", faint());
            ui.add_space(6.0);
        }) };
        self.tracker.scrolled(at);
        self.tracker.nav.asked = tracker::asked(ctx);
        // Of somebody who was in the match that has just ended there is something new.
        if cfg.siege.app.fresh
            && let Some(ended) = who.as_ref().and_then(|w| crate::board::ended(&w.id))
        {
            tracker::renew_after(&self.tracker.nav.asked, ended);
        }
        self.claim_sheet(ctx, cfg, ctx.screen_rect());
        if let Some(to) = self.tracker.next.take() {
            self.tracker.go(cfg, to);
        }
    }

    /// The home or a player's page, once their profile is in.
    fn tracker_one(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, who: &Player, me: Option<&Player>) {
        let answer = tracker::get(ctx, &tracker::path_of(who));
        // Their name, level and picture change now and then: what is kept keeps up.
        let fresh = answer.ready().and_then(tracker::player_of);
        if let Some(p) = &fresh {
            if self.tracker.tab == Tab::Player {
                if self.tracker.viewing.as_ref() != Some(p) {
                    self.tracker.viewing = Some(p.clone());
                    cfg.tracker.looked_at(p);
                }
            } else if me.is_some_and(|me| me.is(p) && me != p) {
                cfg.tracker.know(p);
            }
        }
        let who = fresh.as_ref().unwrap_or(who);
        if let (Some(profile), Some(_)) = (answer.ready(), config)
            && std::mem::take(&mut self.tracker.here.usual)
        {
            let played = filters::playlists_of(config, profile);
            let f = &mut self.tracker.here.filters;
            f.playlist = f.playlist.take().filter(|p| played.contains(p));
        }
        match (self.tracker.tab, answer.ready()) {
            (Tab::Home, Some(profile)) => self.tracker_home(ui, ctx, cfg, config, profile, who),
            (Tab::Home, None) => {
                waiting(ui, &answer);
                ui.add_space(GAP);
            }
            _ => self.tracker_person(ui, ctx, cfg, config, &answer, who, self.tracker.tab == Tab::Mine),
        }
    }

    /// Said in place of a whole page that streamer mode keeps to oneself. True when that is so.
    fn kept_back(&mut self, ui: &mut egui::Ui, who: Option<&Player>, me: Option<&Player>) -> bool {
        let mine = self.tracker.tab != Tab::Versus && who.zip(me).is_some_and(|(w, m)| w.is(m));
        let says = if mine && veil::hides(|h| h.profile) {
            "Streamer mode hides your profile."
        } else if (who.is_some() || self.tracker.tab == Tab::Versus) && veil::hides(|h| h.stats) {
            "Streamer mode hides careers."
        } else {
            return false;
        };
        self.kept_note(ui, says);
        true
    }

    /// Says what streamer mode hides here, with the way to where that is chosen.
    pub(super) fn kept_note(&mut self, ui: &mut egui::Ui, says: &str) {
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(rt(says).size(14.0).color(ink()));
                ui.add_space(10.0);
                if ui.add(ghost_button("Privacy settings")).clicked() {
                    self.siege.open_privacy();
                    self.tracker.next = Some(Place::Settings);
                }
            });
            ui.add_space(20.0);
        });
        ui.add_space(GAP);
    }

    /// The choices over a page, in as many rows as they need. Another season, playlist or map
    /// has a list of matches of its own, which starts from the latest again.
    pub(super) fn choices(&mut self, ui: &mut egui::Ui, config: Option<&Value>, profile: &Value, picks: &[Pick]) {
        let played = tracker::seasons_of(config, profile);
        let (now, offset) = (spans::now(), tracker::clock_offset());
        const APART: f32 = 12.0;
        let mut rest = picks;
        while !rest.is_empty() {
            let mut wide = 0.0;
            let fit = rest.iter().take_while(|p| {
                wide += p.wide() + APART;
                wide - APART <= ui.available_width()
            }).count().max(1);
            let (row, later) = rest.split_at(fit);
            rest = later;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = APART;
                for pick in row {
                    if *pick == Pick::Platform {
                        self.platform_choice(ui, config, profile);
                        continue;
                    }
                    let here = &mut self.tracker.here;
                    let another = match pick {
                        Pick::Season(every) => filters::season(ui, config, &played, &mut here.filters, *every),
                        Pick::Playlist => filters::playlist(ui, config, profile, &mut here.filters.playlist),
                        Pick::Map => filters::map(ui, config, &mut here.filters.map),
                        Pick::Outcome => {
                            filters::outcome(ui, &mut here.filters.outcome);
                            false
                        }
                        Pick::Side => {
                            labelled(ui, "Side", |ui| {
                                super::theme::segmented(ui, &mut here.filters.side, &[(0, "Both"), (1, "Attackers"), (2, "Defenders")]);
                            });
                            false
                        }
                        Pick::Role => {
                            filters::role(ui, config, here.filters.side, &mut here.filters.role);
                            false
                        }
                        Pick::Span(usual) => {
                            let on = here.filters.current(config, &played);
                            let shown = if on { here.filters.span.unwrap_or(*usual) } else { Span::Season };
                            if on {
                                labelled(ui, "Time", |ui| filters::span(ui, "filter-span", 152.0, shown, &mut here.filters.span, &mut here.dating, spans::day_at(now, offset)));
                            } else {
                                filters::closed(ui, "Time", 152.0, shown.name(), "Only the season being played has recent days to choose from");
                            }
                            false
                        }
                        Pick::Platform => false,
                    };
                    if another {
                        here.older = 0;
                    }
                }
            });
            ui.add_space(8.0);
        }
        ui.add_space(GAP - 8.0);
        if picks.iter().any(|p| matches!(p, Pick::Span(_))) {
            let here = &mut self.tracker.here;
            filters::calendar(ui, &mut here.dating, &mut here.filters.span, now, offset);
        }
    }

    /// Which of the platforms the same account is on the home is about.
    fn platform_choice(&mut self, ui: &mut egui::Ui, config: Option<&Value>, profile: &Value) {
        let name = |p: &str| tracker::name(config, "platforms", p);
        let here = profile["platform"].as_str().unwrap_or("pc");
        let others: Vec<Player> = profile["platform_profiles"].as_array().into_iter().flatten().filter_map(tracker::player_of).filter(|p| p.platform != here).collect();
        if others.is_empty() {
            return filters::closed(ui, "Platform", 120.0, name(here), "stats.cc knows this account on no other platform");
        }
        labelled(ui, "Platform", |ui| {
            egui::ComboBox::from_id_salt("filter-platform").width(120.0).selected_text(plain(name(here))).show_ui(ui, |ui| {
                let _ = ui.selectable_label(true, plain(name(here)));
                for p in others {
                    if ui.selectable_label(false, plain(name(&p.platform))).on_hover_text(plain(veil::called(&p))).clicked() {
                        // The same choices go on for the other platform.
                        self.tracker.shown = Some(p.clone());
                        self.tracker.other = Some(p);
                    }
                }
            });
        });
    }

    /// Dev aid: PADLOOM_SNAPSHOT_TRACKER="pc|Name|matches||mine" poses a snapshot as that player
    /// on that tab. The fourth part is what is opened up (a match, an operator, a map, somebody
    /// met), a name to search for, or how far along a made-up match is; without "mine" the player is someone looked up. The sixth
    /// is a stretch of time, by its number in the list of them.
    pub(super) fn tracker_pose(&mut self, cfg: &mut Config) {
        let Ok(pose) = std::env::var("PADLOOM_SNAPSHOT_TRACKER") else { return };
        let parts: Vec<&str> = pose.split('|').collect();
        let part = |n: usize| parts.get(n).copied().unwrap_or("");
        let who = Player { platform: part(0).to_string(), username: part(1).to_string(), ..Default::default() };
        let other = |name: &str, level: u32| Player { platform: "pc".into(), username: name.into(), level, ..Default::default() };
        let mine = part(4) == "mine";
        cfg.tracker.unclaim();
        cfg.tracker.recent = vec![other("Nordwind", 184), other("Rook.main", 96), other("tachanka_lmg", 412)];
        if part(2) != "who" {
            cfg.tracker.claim(&if mine { who.clone() } else { other("Nordwind", 184) });
        }
        if std::mem::replace(&mut self.tracker.posed, true) {
            return;
        }
        let t = &mut self.tracker;
        if !mine && part(2) != "who" {
            t.viewing = Some(who.clone());
        }
        t.shown = Some(who.clone());
        t.here.filters.span = part(5).parse().ok().and_then(|n: usize| super::tracker_spans::SPANS.get(n).copied()).or(match part(5) {
            // Two days of the sample's own.
            "dates" => Some(Span::Dates(20_807, 20_809)),
            _ => None,
        });
        let on = |part: Part| (if mine { Tab::Mine } else { Tab::Player }, part);
        let opened = part(3).to_string();
        (t.tab, t.here.part) = match part(2) {
            "profile" => on(Part::Home),
            "matches" | "match" => on(Part::Matches),
            "seasons" => on(Part::Seasons),
            "encounters" | "encounter" => on(Part::Encounters),
            "operators" | "operator" => on(Part::Operators),
            "maps" | "map" => on(Part::Maps),
            "linked" => on(Part::Linked),
            "leaderboard" => (Tab::Board, Part::Home),
            "compare" => (Tab::Versus, Part::Home),
            "live" => (Tab::Live, Part::Home),
            p if p.starts_with("settings") => {
                self.siege.posed(p.trim_start_matches("settings").trim_start_matches(':'), &mut cfg.siege);
                (Tab::Settings, Part::Home)
            }
            _ => (Tab::Home, Part::Home),
        };
        match part(2) {
            "home:matches" => t.home = Part::Matches,
            "home:operators" => t.home = Part::Operators,
            "home:maps" => t.home = Part::Maps,
            "compare" => t.versus = Some([who, other("Nordwind", 184)]),
            "search" => {
                t.find.query = opened.clone();
                t.find.asked = (!opened.is_empty()).then(|| (0, opened));
                t.find.open = true;
                t.find.platforms = part(5) == "platforms";
            }
            "pick" => {
                t.tab = Tab::Mine;
                t.picking = true;
                t.pick.open = true;
            }
            "calendar" => t.here.dating = Some(Dating::at(spans::day_at(spans::now(), tracker::clock_offset()))),
            _ if opened.is_empty() => {}
            "live" => super::over::pose_match(&opened),
            "match" | "matches" => t.here.detail = Some(Detail::Match(opened)),
            "operator" => t.here.detail = Some(Detail::Operator(opened)),
            "map" => t.here.detail = Some(Detail::Map(opened)),
            "encounter" => t.here.detail = Some(Detail::Encounter(Player { id: opened, platform: "pc".into(), ..Default::default() })),
            _ => {}
        }
    }

    /// What the cards of a season are about: the season and playlist chosen. With every season
    /// chosen it is the newest.
    pub(super) fn tracker_seen<'a>(&self, config: Option<&'a Value>, profile: &'a Value, id: &'a str) -> Option<Seen<'a>> {
        let played = tracker::seasons_of(config, profile);
        let filters = &self.tracker.here.filters;
        let season = filters.season_of(config, &played).or_else(|| filters::newest(config, &played))?;
        self.tracker_season(config, profile, id, &season, filters.playlist.clone())
    }

    /// One season of a player's, in one playlist or in all of them.
    pub(super) fn tracker_season<'a>(&self, config: Option<&'a Value>, profile: &'a Value, id: &'a str, season: &str, playlist: Option<String>) -> Option<Seen<'a>> {
        let seasons = tracker::seasons_of(config, profile);
        let season = seasons.iter().find(|s| *s == season)?.clone();
        // Each playlist keeps its own record. Which playlists a season had comes from the rank registry.
        use crate::ranks::Playlist;
        let when = config.map_or((0, 0), |c| (tracker::n(&c["seasons"][&season]["year"]) as u8, tracker::n(&c["seasons"][&season]["season"]) as u8));
        let split = crate::ranks::available_playlists(when.0, when.1, None).contains(&Playlist::RankedFlex);
        let ranks = [
            (if split { Playlist::RankedFlex } else { Playlist::Ranked }.name(), &profile["ranked_season_records"][&season]),
            (Playlist::RankedSoloDuo.name(), &profile["ranked_solo_season_records"][&season]),
            (Playlist::Legend.name(), &profile["legend_season_records"][&season]),
        ];
        let totals = tracker::totals(config, profile, &season, playlist.as_deref());
        let before = seasons.iter().position(|s| *s == season).and_then(|i| seasons.get(i + 1)).map(|s| tracker::totals(config, profile, s, playlist.as_deref())).filter(|b| b.matches > 0.0);
        Some(Seen { config, profile, id, season, playlist, when, ranks, totals, before })
    }
}

/// Said over a page whose answers couldn't be brought up to date: how old they are, why, and
/// the way to try again.
fn aged(ui: &mut egui::Ui, age: std::time::Duration, why: &str) {
    let minutes = (age.as_secs() / 60) as f64;
    let old = if minutes < 1.0 { ts("Shown from less than a minute ago.") } else { tf!("Shown from {} ago.", hours(age.as_secs_f64())) };
    egui::Frame::none().fill(super::theme::pal().inset).stroke(egui::Stroke::new(1.0_f32, line())).rounding(egui::Rounding::same(9.0)).inner_margin(egui::Margin::symmetric(14.0, 8.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            roomy(ui);
            ui.label(plain(old).size(13.0).color(gold()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(ghost_button("Try again")).on_hover_text(tx("Asks stats.cc again")).clicked() {
                    tracker::retry();
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(plain(why).size(13.0).color(muted())).truncate()));
            });
        });
    });
    ui.add_space(GAP);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_opens_on_the_page_of_the_settings() {
        use ProfileTab::*;
        assert_eq!([Overview, Matches, Seasons, Encounters, Operators, Maps].map(Part::of), [Part::Home, Part::Matches, Part::Seasons, Part::Encounters, Part::Operators, Part::Maps]);
        // As it comes, that is the overview, with nothing chosen yet.
        let here = { let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()); Here::fresh() };
        assert!(here.part == Part::Home && here.filters == Filters::default());
    }
}
