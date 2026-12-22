//! The Tracker tab: Rainbow Six Siege stats from stats.cc, for you or any player you look up.

use super::theme::*;
use super::App;
use crate::model::Config;
use crate::tracker::{self, Answer};
use eframe::egui::{self, vec2, Color32, RichText};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Overview,
    Matches,
    Operators,
    Maps,
    Leaderboard,
    Search,
}

/// What the page remembers while the app is open.
#[derive(Default)]
pub(super) struct Ui {
    tab: Tab,
    /// Someone looked up, shown in place of you: platform and name.
    viewing: Option<(String, String)>,
    /// The season and playlist the overview is for; none is the current season and every playlist.
    season: Option<String>,
    playlist: Option<String>,
    /// The match that is open in the Matches tab.
    open_match: Option<String>,
    /// What is typed into the search box, and what was last searched for.
    query: String,
    searched: Option<(String, String)>,
    search_platform: usize,
    board_platform: usize,
    /// The name and platform being typed in before they are saved as yours.
    my_name: String,
    /// The after-match card was asked for, to see it.
    preview: bool,
    my_platform: usize,
}

const PLATFORMS: [(&str, &str); 3] = [("pc", "PC"), ("playstation", "PlayStation"), ("xbox", "Xbox")];

/// Whether Siege is on this PC, so the tab is worth showing. Looked up once.
pub(super) fn siege_installed() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| crate::games::installed().iter().any(|g| g.name.to_lowercase().contains("rainbow six")))
}

fn num(v: f64) -> String {
    let digits = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0.0 { format!("-{out}") } else { out }
}

fn signed(v: f64) -> String {
    if v > 0.0 { format!("+{}", num(v)) } else { num(v) }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Text that is a name or a number from stats.cc: shown as it is, never translated.
fn plain(text: impl Into<String>) -> RichText {
    RichText::new(text)
}

fn note(ui: &mut egui::Ui, text: impl Into<String>, colour: Color32) {
    ui.add(egui::Label::new(rt(text).size(12.0).color(colour)).wrap());
}

/// A box with one number in it.
fn tile(ui: &mut egui::Ui, width: f32, label: &str, value: String, under: String) {
    egui::Frame::none().fill(pal().card_hi).rounding(egui::Rounding::same(10.0)).inner_margin(egui::Margin::symmetric(14.0, 10.0)).show(ui, |ui| {
        ui.set_width(width - 28.0);
        ui.vertical(|ui| {
            ui.label(rt(label).size(11.5).color(pal().muted));
            ui.label(plain(value).size(22.0).strong().color(pal().text));
            ui.label(plain(under).size(11.0).color(pal().faint));
        });
    });
}

/// What an answer is doing, said in place of it. True when there is something to show.
fn waiting(ui: &mut egui::Ui, answer: &Answer) -> bool {
    match answer {
        Answer::Ready(_) => true,
        Answer::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(rt("Asking stats.cc").size(12.0).color(pal().muted));
            });
            false
        }
        Answer::Problem(why) => {
            note(ui, why.clone(), pal().face_y);
            false
        }
    }
}

/// A rank's picture at a size, made once and kept: the built-in PNG brought down to the dots
/// it will fill, so it stays sharp when small and on a scaled-up screen.
fn rank_texture(ctx: &egui::Context, name: &'static str, size: f32) -> Option<egui::TextureHandle> {
    let px = ((size * ctx.pixels_per_point()).ceil() as u32).clamp(8, 512);
    let id = egui::Id::new(("rank-art", name, px));
    if let Some(kept) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(kept);
    }
    let art = crate::toast::Art::of(crate::ranks::art(name)?)?.sized(px);
    let texture = ctx.load_texture(format!("rank-{name}-{px}"), egui::ColorImage::from_rgba_premultiplied([art.side as usize, art.side as usize], &art.dots), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// A rank's badge: the game's own picture for it, with its name when pointed at. A rank with
/// no picture leaves its space empty rather than show a stand-in.
fn rank_badge(ui: &mut egui::Ui, config: Option<&Value>, rank: &str, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    if let Some(texture) = crate::ranks::icon_for_slug(rank).and_then(|name| rank_texture(ui.ctx(), name, size)) {
        ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    }
    if rank.is_empty() { response } else { response.on_hover_text(tracker::name(config, "ranks", rank)) }
}

fn outcome_colour(outcome: &str) -> Color32 {
    match outcome {
        "win" => pal().teal,
        "loss" => pal().danger,
        _ => pal().muted,
    }
}

/// A table's heading row.
fn heads(ui: &mut egui::Ui, names: &[&str]) {
    for name in names {
        ui.label(rt(*name).size(11.0).color(pal().faint));
    }
    ui.end_row();
}

fn cell(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(plain(text).size(12.5).color(pal().text));
}

impl App {
    pub(super) fn tracker_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        // Dev aid: PADLOOM_SNAPSHOT_TRACKER="pc|Name|matches" poses a snapshot as that player on that tab.
        if let (true, Ok(pose)) = (self.snapshot.is_some() && self.tracker.viewing.is_none(), std::env::var("PADLOOM_SNAPSHOT_TRACKER")) {
            let mut parts = pose.split('|');
            self.tracker.viewing = Some((parts.next().unwrap_or("pc").to_string(), parts.next().unwrap_or_default().to_string()));
            self.tracker.tab = match parts.next() {
                Some("matches") => Tab::Matches,
                Some("operators") => Tab::Operators,
                Some("maps") => Tab::Maps,
                Some("leaderboard") => Tab::Leaderboard,
                _ => Tab::Overview,
            };
            self.tracker.open_match = parts.next().map(str::to_string);
        }
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(rt("Tracker"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // The credit stats.cc asks for, on the same screen as its numbers.
                    ui.hyperlink_to(plain("stats.cc").size(12.5), tracker::SITE);
                    ui.label(rt("Powered by").size(12.5).color(pal().muted));
                    if tracker::busy() {
                        ui.spinner();
                    }
                });
            });
            ui.add_space(2.0);
            note(ui, "Rainbow Six Siege stats for you or any player: seasons, finished matches, operators and maps. stats.cc has a match a minute or two after it ends, not while it is played.", pal().muted);
            ui.add_space(8.0);

            let config = tracker::get(ctx, "/config");
            let config = config.ready().cloned();
            let config = config.as_ref();

            // Whose numbers: someone looked up, or you.
            let mine = (!cfg.tracker.username.is_empty()).then(|| (cfg.tracker.platform.clone(), cfg.tracker.username.clone()));
            let who = self.tracker.viewing.clone().or(mine.clone());

            let mut tabs = vec![(Tab::Overview, "Overview"), (Tab::Matches, "Matches"), (Tab::Operators, "Operators"), (Tab::Maps, "Maps"), (Tab::Leaderboard, "Leaderboard"), (Tab::Search, "Search")];
            if who.is_none() {
                tabs.retain(|(t, _)| matches!(t, Tab::Overview | Tab::Leaderboard | Tab::Search));
            }
            ui.horizontal(|ui| {
                segmented(ui, &mut self.tracker.tab, &tabs);
            });
            ui.add_space(8.0);

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                match self.tracker.tab {
                    Tab::Leaderboard => return self.tracker_board(ui, ctx, config),
                    Tab::Search => return self.tracker_search(ui, ctx, config),
                    _ => {}
                }
                let Some((platform, username)) = who else {
                    return self.tracker_who(ui, cfg);
                };
                let profile = tracker::get(ctx, &format!("/profile/{platform}/{username}"));
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let known = profile.ready();
                        ui.label(plain(known.and_then(|p| p["username"].as_str()).unwrap_or(&username)).size(17.0).strong().color(pal().text));
                        ui.label(plain(tracker::name(config, "platforms", &platform)).size(12.0).color(pal().muted));
                        if let Some(p) = known {
                            ui.label(rt(tf!("Level {}", num(tracker::n(&p["level"])))).size(12.0).color(pal().muted));
                            if p["is_cheating_banned"].as_bool() == Some(true) {
                                ui.label(rt("Banned for cheating").size(12.0).color(pal().danger));
                            }
                            if let Some(at) = p["updated_at"].as_str() {
                                ui.label(rt(tf!("updated {}", tracker::ago(at))).size(11.5).color(pal().faint));
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if self.tracker.viewing.is_some() {
                                if ui.add(ghost_button(if mine.is_some() { "Back to me" } else { "Close" })).clicked() {
                                    self.tracker.viewing = None;
                                    self.tracker.open_match = None;
                                }
                                if ui.add(ghost_button("This is me")).clicked() {
                                    cfg.tracker.platform = platform.clone();
                                    cfg.tracker.username = username.clone();
                                    self.tracker.viewing = None;
                                }
                            } else if ui.add(ghost_button("Change player")).clicked() {
                                self.tracker.my_name = cfg.tracker.username.clone();
                                cfg.tracker.username.clear();
                            }
                            if ui.add(ghost_button("Refresh")).on_hover_text(tx("Asks stats.cc again. Its own numbers change a minute or two after a match ends")).clicked() {
                                if let Some(id) = known.and_then(|p| p["id"].as_str()) {
                                    tracker::forget(id, &platform, &username);
                                }
                            }
                        });
                    });
                });
                ui.add_space(8.0);
                if !waiting(ui, &profile) {
                    return;
                }
                let Some(profile) = profile.ready() else { return };
                if profile["hidden"].as_bool() == Some(true) {
                    return note(ui, "This player has hidden their stats.", pal().muted);
                }
                let Some(id) = profile["id"].as_str().map(str::to_string) else { return };
                match self.tracker.tab {
                    Tab::Overview => self.tracker_overview(ui, ctx, cfg, config, profile, &id),
                    Tab::Matches => self.tracker_matches(ui, ctx, config, &id),
                    Tab::Operators => tracker_operators(ui, ctx, config, &id),
                    Tab::Maps => tracker_maps(ui, ctx, config, &id),
                    _ => {}
                }
            });
        });
    }

    /// Asked once: which player is you.
    fn tracker_who(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Which player are you?");
            note(ui, "Your Ubisoft name, as it shows in Siege. Padloom looks it up on stats.cc; nothing about you is sent anywhere else.", pal().muted);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let typed = ui.add(egui::TextEdit::singleline(&mut self.tracker.my_name).hint_text(tx("Ubisoft name")).desired_width(220.0));
                let options: Vec<(usize, &str)> = PLATFORMS.iter().enumerate().map(|(i, (_, name))| (i, *name)).collect();
                segmented(ui, &mut self.tracker.my_platform, &options);
                let name = tracker::clean_name(&self.tracker.my_name);
                let go = ui.add_enabled(!name.is_empty(), primary_button("Show my stats")).clicked() || (typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !name.is_empty());
                if go {
                    cfg.tracker.username = name;
                    cfg.tracker.platform = PLATFORMS[self.tracker.my_platform.min(2)].0.to_string();
                }
            });
        });
    }

    fn tracker_overview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, profile: &Value, id: &str) {
        let seasons = tracker::seasons_of(config, profile);
        let current = tracker::current_season(config).filter(|s| seasons.contains(s)).or_else(|| seasons.first().cloned());
        let season = self.tracker.season.clone().filter(|s| seasons.contains(s)).or(current);
        let Some(season) = season else {
            return note(ui, "stats.cc has no matches for this player yet.", pal().muted);
        };
        // The playlists this player has anything in that season.
        let mut playlists: Vec<String> = profile["season_mode_records"][&season].as_object().into_iter().flatten().filter_map(|(mode, _)| config?["modes"][mode.as_str()]["playlist"].as_str().map(str::to_string)).collect();
        playlists.sort();
        playlists.dedup();
        let playlist = self.tracker.playlist.clone().filter(|p| playlists.contains(p));

        ui.horizontal(|ui| {
            ui.label(rt("Season").size(12.0).color(pal().muted));
            egui::ComboBox::from_id_salt("tracker-season").selected_text(plain(tracker::name(config, "seasons", &season))).show_ui(ui, |ui| {
                for s in &seasons {
                    if ui.selectable_label(*s == season, plain(tracker::name(config, "seasons", s))).clicked() {
                        self.tracker.season = Some(s.clone());
                    }
                }
            });
            ui.add_space(10.0);
            ui.label(rt("Playlist").size(12.0).color(pal().muted));
            egui::ComboBox::from_id_salt("tracker-playlist").selected_text(playlist.as_deref().map_or_else(|| rt("All"), |p| plain(tracker::name(config, "playlists", p)))).show_ui(ui, |ui| {
                if ui.selectable_label(playlist.is_none(), rt("All")).clicked() {
                    self.tracker.playlist = None;
                }
                for p in &playlists {
                    if ui.selectable_label(playlist.as_ref() == Some(p), plain(tracker::name(config, "playlists", p))).clicked() {
                        self.tracker.playlist = Some(p.clone());
                    }
                }
            });
        });
        ui.add_space(8.0);

        // Rank, for each ranked queue played that season.
        // Each playlist keeps its own record. Which playlists a season had comes from the rank registry.
        use crate::ranks::Playlist;
        let when = config.map_or((0, 0), |c| (tracker::n(&c["seasons"][&season]["year"]) as u8, tracker::n(&c["seasons"][&season]["season"]) as u8));
        let split = crate::ranks::available_playlists(when.0, when.1, None).contains(&Playlist::RankedFlex);
        let ranks = [
            (if split { Playlist::RankedFlex } else { Playlist::Ranked }.name(), &profile["ranked_season_records"][&season]),
            (Playlist::RankedSoloDuo.name(), &profile["ranked_solo_season_records"][&season]),
            (Playlist::Legend.name(), &profile["legend_season_records"][&season]),
        ];
        if ranks.iter().any(|(_, r)| r.is_object()) {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    for (queue, rec) in ranks {
                        let Some(rank) = rec["rank"].as_str() else { continue };
                        rank_badge(ui, config, rank, 76.0);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(rt(queue).size(11.5).color(pal().muted));
                            ui.label(plain(tracker::name(config, "ranks", rank)).size(20.0).strong().color(tracker::rank_colour(config, rank).map_or(pal().text, rgb)));
                            ui.label(rt(tf!("{} RP", num(tracker::n(&rec["rank_points"])))).size(14.0).strong().color(pal().text));
                            if let Some(best) = rec["max_rank"].as_str() {
                                ui.label(rt(tf!("best {} at {} RP", tracker::name(config, "ranks", best), num(tracker::n(&rec["max_rank_points"])))).size(11.5).color(pal().faint));
                            }
                        });
                        ui.add_space(44.0);
                    }
                });
            });
            ui.add_space(8.0);
        }

        // The season's whole ladder, from the registry, with this player's ranks lit.
        let ladder = crate::ranks::available_ranks(when.0, when.1, None);
        if !ladder.is_empty() {
            let mine: Vec<&'static str> = ranks.iter().filter_map(|(_, rec)| crate::ranks::icon_for_slug(rec["rank"].as_str()?)).collect();
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(1.0, 2.0);
                    for rank in ladder {
                        let Some(meta) = crate::ranks::historical_rank_metadata(rank, when.0, when.1) else { continue };
                        let Some(icon) = meta.icon else { continue };
                        let lit = mine.contains(&icon);
                        let size = if lit { 40.0 } else { 26.0 };
                        let (rect, response) = ui.allocate_exact_size(vec2(size, 40.0), egui::Sense::hover());
                        if let Some(texture) = rank_texture(ui.ctx(), icon, size) {
                            let at = egui::Rect::from_center_size(rect.center(), vec2(size, size));
                            ui.painter().image(texture.id(), at, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), if lit { Color32::WHITE } else { Color32::WHITE.gamma_multiply(0.38) });
                        }
                        let spans = meta.ranges.iter().map(|(from, to)| format!("{} \u{2013} {}", crate::ranks::season_name(*from), to.map(crate::ranks::season_name).unwrap_or_default())).collect::<Vec<_>>().join(", ");
                        response.on_hover_text(format!("{}\n{}  \u{00B7}  {}", meta.name, meta.system, spans.trim_end()));
                    }
                });
            });
            ui.add_space(8.0);
        }

        let t = tracker::totals(config, profile, &season, playlist.as_deref());
        let wide = ((ui.available_width() - 3.0 * 8.0) / 4.0).max(120.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            tile(ui, wide, "Matches played", num(t.matches), tf!("{} won, {} lost, {} left", num(t.wins), num(t.losses), num(t.abandons)));
            tile(ui, wide, "Win rate", format!("{:.1}%", t.win_rate()), String::new());
            tile(ui, wide, "K/D", format!("{:.2}", t.kd()), tf!("{} kills, {} deaths", num(t.kills), num(t.deaths)));
            tile(ui, wide, "Headshots", format!("{:.1}%", t.headshot_rate()), tf!("{} assists", num(t.assists)));
        });
        ui.add_space(8.0);

        // The last day, and the season's rank points match by match.
        let day = tracker::get(ctx, &format!("/profile/{id}/summary"));
        let sessions = tracker::get(ctx, &format!("/profile/{id}/sessions"));
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Last 24 hours");
            if let Some(d) = day.ready() {
                if tracker::n(&d["matches"]) == 0.0 {
                    note(ui, "No matches in the last day.", pal().muted);
                } else {
                    let streak = tracker::n(&d["streak"]);
                    let run = if streak > 1.0 { tf!(", {} wins in a row", num(streak)) } else if streak < -1.0 { tf!(", {} losses in a row", num(-streak)) } else { String::new() };
                    ui.label(rt(tf!("{} matches: {} won, {} lost, {} left. {} kills, {} deaths{run}", num(tracker::n(&d["matches"])), num(tracker::n(&d["wins"])), num(tracker::n(&d["losses"])), num(tracker::n(&d["abandons"])), num(tracker::n(&d["kills"])), num(tracker::n(&d["deaths"])))).size(12.5).color(pal().text));
                    let rp = tracker::n(&d["rank_points_delta"]);
                    if rp != 0.0 {
                        ui.label(rt(tf!("{} RP", signed(rp))).size(12.5).color(if rp > 0.0 { pal().teal } else { pal().danger }));
                    }
                }
            } else {
                waiting(ui, &day);
            }
        });
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Rank points this season");
            let Some(list) = sessions.ready().and_then(Value::as_array) else {
                waiting(ui, &sessions);
                return;
            };
            // Newest first as it comes; drawn oldest first.
            // A match before the season's rank is given has no points yet, and isn't drawn.
            let points: Vec<f64> = list.iter().rev().map(|s| tracker::n(&s["rank_points"])).filter(|p| *p > 0.0).collect();
            if points.len() < 2 {
                return note(ui, "Not enough ranked matches this season to draw.", pal().muted);
            }
            let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), egui::Sense::hover());
            let span = (hi - lo).max(1.0);
            let at = |i: usize, p: f64| egui::pos2(rect.left() + 4.0 + (rect.width() - 8.0) * i as f32 / (points.len() - 1) as f32, rect.bottom() - 14.0 - (rect.height() - 28.0) * ((p - lo) / span) as f32);
            let line: Vec<egui::Pos2> = points.iter().enumerate().map(|(i, p)| at(i, *p)).collect();
            let painter = ui.painter();
            painter.add(egui::Shape::line(line.clone(), egui::Stroke::new(2.0_f32, pal().accent)));
            for dot in &line {
                painter.circle_filled(*dot, 2.5, pal().accent);
            }
            let small = egui::FontId::proportional(11.0);
            painter.text(rect.left_top(), egui::Align2::LEFT_TOP, num(hi), small.clone(), pal().faint);
            painter.text(rect.left_bottom(), egui::Align2::LEFT_BOTTOM, num(lo), small.clone(), pal().faint);
            painter.text(rect.right_bottom(), egui::Align2::RIGHT_BOTTOM, ts(tf!("{} matches, now {} RP", points.len(), num(*points.last().unwrap_or(&0.0)))), small, pal().faint);
        });
        // The card after a match is for your own matches, so it is set only on your own page.
        if self.tracker.viewing.is_none() {
            ui.add_space(8.0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                toggle_row(ui, "Card after each match", "While Siege is running, Padloom asks stats.cc every few minutes and puts your result, rank points and report in the corner of the screen when a match is in, a minute or two after it ends. It never takes the mouse or the keyboard.", &mut cfg.tracker.card);
                if ui.add(ghost_button("Show the last one now")).clicked() {
                    self.tracker.preview = true;
                }
            });
        }
        if self.tracker.preview {
            match tracker::get(ctx, &format!("/profile/{id}/matches?limit=20")) {
                Answer::Ready(list) => {
                    self.tracker.preview = false;
                    if list[0].is_object() {
                        tracker::show_card(config, &list[0]);
                    }
                }
                Answer::Problem(_) => self.tracker.preview = false,
                Answer::Loading => {}
            }
        }
    }

    fn tracker_matches(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, id: &str) {
        let matches = tracker::get(ctx, &format!("/profile/{id}/matches?limit=20"));
        if !waiting(ui, &matches) {
            return;
        }
        let Some(list) = matches.ready().and_then(Value::as_array) else { return };
        if list.is_empty() {
            return note(ui, "stats.cc has no matches for this player yet.", pal().muted);
        }
        for m in list {
            let Some(match_id) = m["id"].as_str() else { continue };
            let me = &m["player_summary"];
            let team = (me["team"].as_u64().unwrap_or(0) as usize).min(1);
            let outcome = me["outcome"].as_str().unwrap_or("");
            let tint = outcome_colour(outcome);
            let open = self.tracker.open_match.as_deref() == Some(match_id);
            // Each match wears its result: a wash of its colour, and a brighter edge when open.
            let frame = card().fill(lerp_color(pal().card, tint, 0.08)).stroke(egui::Stroke::new(1.0_f32, lerp_color(pal().border, tint, if open { 0.7 } else { 0.28 })));
            let shown = frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (bar, _) = ui.allocate_exact_size(vec2(5.0, 44.0), egui::Sense::hover());
                    ui.painter().rect_filled(bar, egui::Rounding::same(2.5), tint);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(plain(tracker::name(config, "profile_match_outcomes", outcome).to_uppercase()).size(15.0).strong().color(tint));
                            ui.label(plain(format!("{} \u{2013} {}", tracker::n(&m["scores"][team]), tracker::n(&m["scores"][1 - team]))).size(20.0).strong().color(pal().text));
                            ui.label(plain(tracker::name(config, "maps", m["map"].as_str().unwrap_or(""))).size(14.5).color(pal().text));
                        });
                        ui.label(plain(format!("{}  \u{00B7}  {}  \u{00B7}  {}", tracker::name(config, "playlists", m["playlist"].as_str().unwrap_or("")), tracker::ago(m["ended_at"].as_str().unwrap_or("")), tracker::length(m["started_at"].as_str().unwrap_or(""), m["ended_at"].as_str().unwrap_or("")))).size(11.5).color(pal().faint));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(plain(if open { "\u{2013}" } else { "+" }).size(16.0).color(pal().muted));
                        if let Some(s) = ["ranked_session", "ranked_solo_session", "legend_session"].iter().map(|k| &m[*k]).find(|s| s.is_object()) {
                            let rp = tracker::n(&s["rank_points_delta"]);
                            ui.label(rt(tf!("{} RP", signed(rp))).size(15.0).strong().color(if rp >= 0.0 { pal().teal } else { pal().danger }));
                            rank_badge(ui, config, s["rank"].as_str().unwrap_or(""), 46.0);
                            ui.add_space(8.0);
                        }
                        let (k, d, a) = (tracker::n(&me["kills"]), tracker::n(&me["deaths"]), tracker::n(&me["assists"]));
                        ui.label(plain(format!("{} / {} / {}", num(k), num(d), num(a))).size(16.0).strong().color(pal().text));
                        ui.label(rt("K / D / A").size(10.5).color(pal().faint));
                    });
                });
                if open {
                    ui.add_space(4.0);
                    self.tracker_match(ui, ctx, config, match_id, id);
                }
            });
            if shown.response.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.tracker.open_match = (!open).then(|| match_id.to_string());
            }
            ui.add_space(6.0);
        }
        note(ui, "The 20 most recent matches.", pal().faint);
    }

    /// One finished match: both teams, and the player's own report.
    fn tracker_match(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, match_id: &str, me: &str) {
        let answer = tracker::get(ctx, &format!("/match/{match_id}"));
        if !waiting(ui, &answer) {
            return;
        }
        let Some(m) = answer.ready() else { return };
        let empty = Vec::new();
        let players = m["player_summaries"].as_array().unwrap_or(&empty);
        let profiles = m["profiles"].as_array().unwrap_or(&empty);
        let my_team = players.iter().find(|p| p["profile_id"].as_str() == Some(me)).and_then(|p| p["team"].as_u64()).unwrap_or(0).min(1);
        // The most kills in the match, whichever team.
        let best = players.iter().max_by(|a, b| tracker::n(&a["kills"]).total_cmp(&tracker::n(&b["kills"]))).and_then(|p| p["profile_id"].as_str());
        let gold = Color32::from_rgb(0xFF, 0xD1, 0x66);
        let mut look_up = None;
        for team in [my_team, 1 - my_team] {
            let ours = team == my_team;
            let tint = if ours { pal().teal } else { pal().danger };
            ui.add_space(8.0);
            egui::Frame::none().fill(tint.gamma_multiply(0.14)).rounding(egui::Rounding::same(8.0)).inner_margin(egui::Margin::symmetric(12.0, 5.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(rt(if ours { "Your team" } else { "Their team" }).size(13.0).strong().color(tint));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(plain(format!("{}", tracker::n(&m["scores"][team as usize]))).size(20.0).strong().color(tint));
                    });
                });
            });
            ui.add_space(4.0);
            egui::Grid::new(("tracker-team", match_id, team)).num_columns(8).striped(true).spacing(vec2(20.0, 6.0)).show(ui, |ui| {
                heads(ui, &["Player", "Rank", "K", "D", "A", "K/D", "Headshots", "First kills / deaths"]);
                let mut team_players: Vec<&Value> = players.iter().filter(|p| p["team"].as_u64() == Some(team)).collect();
                team_players.sort_by(|a, b| tracker::n(&b["kills"]).total_cmp(&tracker::n(&a["kills"])));
                for p in team_players {
                    let pid = p["profile_id"].as_str().unwrap_or("");
                    let prof = profiles.iter().find(|q| q["id"].as_str() == Some(pid));
                    let name = p["username"].as_str().or_else(|| prof.and_then(|q| q["username"].as_str())).unwrap_or("?");
                    let mine = pid == me;
                    ui.horizontal(|ui| {
                        // The same width in both teams' tables, so their columns line up.
                        ui.set_min_width(210.0);
                        let label = ui.add(egui::Label::new(plain(name).size(13.0).strong().color(if mine { pal().accent } else { pal().text })).sense(egui::Sense::click()));
                        if !mine {
                            if let Some(platform) = prof.and_then(|q| q["platform"].as_str()) {
                                if label.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Look this player up")).clicked() {
                                    look_up = Some((platform.to_string(), name.to_string()));
                                }
                            }
                        }
                        if best == Some(pid) {
                            egui::Frame::none().fill(gold.gamma_multiply(0.18)).rounding(egui::Rounding::same(4.0)).inner_margin(egui::Margin::symmetric(5.0, 0.0)).show(ui, |ui| {
                                ui.label(rt("Most kills").size(10.5).strong().color(gold));
                            });
                        }
                    });
                    let rank = prof.and_then(|q| ["ranked_session", "ranked_solo_session", "legend_session"].iter().find_map(|k| q[*k]["rank"].as_str())).unwrap_or("");
                    ui.horizontal(|ui| {
                        ui.set_min_width(104.0);
                        rank_badge(ui, config, rank, 28.0);
                        if !rank.is_empty() {
                            ui.label(plain(tracker::name(config, "ranks", rank)).size(12.0).color(tracker::rank_colour(config, rank).map_or(pal().muted, rgb)));
                        }
                    });
                    let (k, d) = (tracker::n(&p["kills"]), tracker::n(&p["deaths"]));
                    cell(ui, num(k));
                    cell(ui, num(d));
                    cell(ui, num(tracker::n(&p["assists"])));
                    let kd = tracker::ratio(k, d);
                    ui.label(plain(format!("{kd:.2}")).size(12.5).strong().color(if kd >= 1.0 { pal().teal } else { pal().muted }));
                    cell(ui, format!("{:.0}%", tracker::share(tracker::n(&p["headshots"]), k)));
                    cell(ui, format!("{} / {}", num(tracker::n(&p["opening_kills"])), num(tracker::n(&p["opening_deaths"]))));
                    ui.end_row();
                }
            });
        }
        if let Some((platform, name)) = look_up {
            self.tracker.viewing = Some((platform, tracker::clean_name(&name)));
            self.tracker.tab = Tab::Overview;
            self.tracker.open_match = None;
        }

        // The player's own report, from the match's totals and its rounds.
        let Some(mine) = players.iter().find(|p| p["profile_id"].as_str() == Some(me)) else { return };
        ui.add_space(12.0);
        ui.label(rt("Your report").size(13.0).strong().color(pal().text));
        ui.add_space(2.0);
        let g = |k: &str| tracker::n(&mine[k]);
        let clutches: f64 = (1..=5).map(|i| g(&format!("clutch_1v{i}_wins"))).sum();
        let wide = ((ui.available_width() - 5.0 * 8.0) / 6.0).max(104.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            tile(ui, wide, "Kills", num(g("kills")), tf!("{} deaths, {} assists", num(g("deaths")), num(g("assists"))));
            tile(ui, wide, "Headshots", format!("{:.0}%", tracker::share(g("headshots"), g("kills"))), String::new());
            tile(ui, wide, "First kills", num(g("opening_kills")), tf!("first to die in {}", num(g("opening_deaths"))));
            tile(ui, wide, "Rounds survived", format!("{} / {}", num(g("round_survivals")), num(g("rounds"))), String::new());
            tile(ui, wide, "Trades", num(g("trades")), String::new());
            tile(ui, wide, "Clutches won", num(clutches), String::new());
        });
        let multi = [("kills_5k", "ace"), ("kills_4k", "4 kills"), ("kills_3k", "3 kills"), ("kills_2k", "2 kills")].iter().filter(|(k, _)| g(k) > 0.0).map(|(k, what)| format!("{} \u{00D7} {}", num(g(k)), ts(*what))).collect::<Vec<_>>().join(", ");
        if !multi.is_empty() {
            ui.add_space(4.0);
            ui.label(rt(tf!("Rounds with several kills: {multi}")).size(12.0).strong().color(gold));
        }
        ui.add_space(8.0);
        // Round by round: a chip each, in the round's colour.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for round in m["rounds"].as_array().unwrap_or(&empty) {
                let Some(r) = round["player_summaries"].as_array().and_then(|l| l.iter().find(|p| p["profile_id"].as_str() == Some(me))) else { continue };
                let outcome = r["outcome"].as_str().unwrap_or("");
                let tint = outcome_colour(outcome);
                let chip = egui::Frame::none().fill(lerp_color(pal().card_hi, tint, 0.16)).stroke(egui::Stroke::new(1.0_f32, tint.gamma_multiply(0.55))).rounding(egui::Rounding::same(8.0)).inner_margin(egui::Margin::symmetric(9.0, 6.0)).show(ui, |ui| {
                    ui.set_width(82.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.horizontal(|ui| {
                            ui.label(plain(num(tracker::n(&round["index"]) + 1.0)).size(11.0).color(pal().faint));
                            ui.label(plain(tracker::name(config, "profile_match_outcomes", outcome)).size(11.5).strong().color(tint));
                        });
                        let operator = r["operator"].as_str();
                        ui.label(plain(operator.map_or_else(|| "\u{2013}".to_string(), |o| tracker::name(config, "operators", o))).size(13.0).strong().color(pal().text));
                        ui.label(plain(format!("{} K   {} D", num(tracker::n(&r["kills"])), num(tracker::n(&r["deaths"])))).size(11.5).color(pal().muted));
                    });
                });
                chip.response.on_hover_text(tracker::name(config, "round_end_reasons", round["end_reason"].as_str().unwrap_or("")));
            }
        });
    }

    fn tracker_board(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>) {
        const FAMILIES: [(&str, &str); 2] = [("pc", "PC"), ("console", "Console")];
        ui.horizontal(|ui| {
            let options: Vec<(usize, &str)> = FAMILIES.iter().enumerate().map(|(i, (_, name))| (i, *name)).collect();
            segmented(ui, &mut self.tracker.board_platform, &options);
            ui.label(rt("The 50 highest rank points this season").size(12.0).color(pal().muted));
        });
        ui.add_space(8.0);
        let family = FAMILIES[self.tracker.board_platform.min(1)].0;
        let board = tracker::get(ctx, &format!("/leaderboard/ranked?stat=rp&platform={family}&per_page=50"));
        if !waiting(ui, &board) {
            return;
        }
        let Some(b) = board.ready() else { return };
        let mut look_up = None;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("tracker-board").num_columns(6).striped(true).spacing(vec2(20.0, 5.0)).show(ui, |ui| {
                heads(ui, &["#", "Player", "Rank", "RP", "Won / lost", "K/D"]);
                for e in b["entries"].as_array().into_iter().flatten() {
                    let p = &e["profile"];
                    cell(ui, num(tracker::n(&e["position"])));
                    let name = p["username"].as_str().unwrap_or("?");
                    if ui.add(egui::Label::new(plain(name).size(12.5).strong().color(pal().text)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        look_up = p["platform"].as_str().map(|pl| (pl.to_string(), name.to_string()));
                    }
                    let rank = p["ranked_season_record"]["rank"].as_str().unwrap_or("");
                    ui.horizontal(|ui| {
                        rank_badge(ui, config, rank, 28.0);
                        ui.label(plain(tracker::name(config, "ranks", rank)).size(12.0).color(tracker::rank_colour(config, rank).map_or(pal().muted, rgb)));
                    });
                    cell(ui, num(tracker::n(&e["value"])));
                    let rec = &p["ranked_season_mode_record"];
                    cell(ui, format!("{} / {}", num(tracker::n(&rec["wins"])), num(tracker::n(&rec["losses"]))));
                    cell(ui, format!("{:.2}", tracker::n(&rec["kd"])));
                    ui.end_row();
                }
            });
        });
        if let Some(at) = b["last_updated"].as_str() {
            note(ui, tf!("Worked out by stats.cc {}.", tracker::ago(at)), pal().faint);
        }
        if let Some((platform, name)) = look_up {
            self.tracker.viewing = Some((platform, tracker::clean_name(&name)));
            self.tracker.tab = Tab::Overview;
        }
    }

    fn tracker_search(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>) {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Find a player");
            ui.horizontal(|ui| {
                let typed = ui.add(egui::TextEdit::singleline(&mut self.tracker.query).hint_text(tx("Ubisoft name, or the start of it")).desired_width(240.0));
                let options: Vec<(usize, &str)> = PLATFORMS.iter().enumerate().map(|(i, (_, name))| (i, *name)).collect();
                segmented(ui, &mut self.tracker.search_platform, &options);
                let name = tracker::clean_name(&self.tracker.query);
                let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                // stats.cc matches the start of a name; a letter or two would match half the game.
                if (ui.add_enabled(name.len() >= 3, primary_button("Search")).clicked() || enter) && name.len() >= 3 {
                    self.tracker.searched = Some((PLATFORMS[self.tracker.search_platform.min(2)].0.to_string(), name));
                }
            });
        });
        ui.add_space(8.0);
        let Some((platform, name)) = self.tracker.searched.clone() else { return };
        let found = tracker::get(ctx, &format!("/search?platform={platform}&username={name}"));
        if !waiting(ui, &found) {
            return;
        }
        let Some(list) = found.ready().and_then(Value::as_array) else { return };
        if list.is_empty() {
            return note(ui, tf!("No player whose name starts with \u{201C}{name}\u{201D} on that platform."), pal().muted);
        }
        for hit in list {
            let p = &hit["profile"];
            let Some(username) = p["username"].as_str() else { continue };
            let shown = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(plain(username).size(14.0).strong().color(pal().text));
                    ui.label(rt(tf!("Level {}", num(tracker::n(&p["level"])))).size(12.0).color(pal().muted));
                    if p["is_cheating_banned"].as_bool() == Some(true) {
                        ui.label(rt("Banned for cheating").size(12.0).color(pal().danger));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(rank) = p["ranked_season_record"]["rank"].as_str() {
                            ui.label(rt(tf!("{} RP", num(tracker::n(&p["ranked_season_record"]["rank_points"])))).size(12.0).color(pal().text));
                            ui.label(plain(tracker::name(config, "ranks", rank)).size(12.5).strong().color(tracker::rank_colour(config, rank).map_or(pal().muted, rgb)));
                            rank_badge(ui, config, rank, 32.0);
                        }
                    });
                });
            });
            if shown.response.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.tracker.viewing = Some((p["platform"].as_str().unwrap_or(&platform).to_string(), tracker::clean_name(username)));
                self.tracker.tab = Tab::Overview;
                self.tracker.open_match = None;
            }
            ui.add_space(6.0);
        }
    }
}

fn tracker_operators(ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, id: &str) {
    let answer = tracker::get(ctx, &format!("/profile/{id}/operators"));
    if !waiting(ui, &answer) {
        return;
    }
    let Some(list) = answer.ready().and_then(Value::as_array) else { return };
    let mut rows: Vec<&Value> = list.iter().filter(|o| tracker::n(&o["rounds_played"]) > 0.0).collect();
    rows.sort_by(|a, b| tracker::n(&b["rounds_played"]).total_cmp(&tracker::n(&a["rounds_played"])));
    if rows.is_empty() {
        return note(ui, "stats.cc has no operator rounds for this player yet.", pal().muted);
    }
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::Grid::new("tracker-operators").num_columns(7).striped(true).spacing(vec2(20.0, 5.0)).show(ui, |ui| {
            heads(ui, &["Operator", "Side", "Rounds", "Rounds won", "K/D", "Headshots", "First kills / deaths"]);
            for o in rows {
                let slug = o["operator"].as_str().unwrap_or("");
                ui.label(plain(tracker::name(config, "operators", slug)).size(12.5).strong().color(tracker::colour(config, "operators", slug).map_or(pal().text, rgb)));
                let side = config.and_then(|c| c["operators"][slug]["side"].as_str()).unwrap_or("");
                ui.label(plain(tracker::name(config, "operator_sides", side)).size(12.0).color(pal().muted));
                cell(ui, num(tracker::n(&o["rounds_played"])));
                cell(ui, format!("{:.0}%", tracker::share(tracker::n(&o["wins"]), tracker::n(&o["wins"]) + tracker::n(&o["losses"]))));
                cell(ui, format!("{:.2}", tracker::ratio(tracker::n(&o["kills"]), tracker::n(&o["deaths"]))));
                cell(ui, format!("{:.0}%", tracker::share(tracker::n(&o["headshots"]), tracker::n(&o["kills"]))));
                cell(ui, format!("{} / {}", num(tracker::n(&o["opening_kills"])), num(tracker::n(&o["opening_deaths"]))));
                ui.end_row();
            }
        });
    });
    note(ui, "Every season and playlist together, most played first.", pal().faint);
}

fn tracker_maps(ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, id: &str) {
    let answer = tracker::get(ctx, &format!("/profile/{id}/maps"));
    if !waiting(ui, &answer) {
        return;
    }
    let Some(list) = answer.ready().and_then(Value::as_array) else { return };
    let mut rows: Vec<&Value> = list.iter().filter(|m| tracker::n(&m["matches_played"]) > 0.0).collect();
    rows.sort_by(|a, b| tracker::n(&b["matches_played"]).total_cmp(&tracker::n(&a["matches_played"])));
    if rows.is_empty() {
        return note(ui, "stats.cc has no maps for this player yet.", pal().muted);
    }
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::Grid::new("tracker-maps").num_columns(6).striped(true).spacing(vec2(20.0, 5.0)).show(ui, |ui| {
            heads(ui, &["Map", "Matches", "Matches won", "Rounds won", "K/D", "Headshots"]);
            for m in rows {
                ui.label(plain(tracker::name(config, "maps", m["map"].as_str().unwrap_or(""))).size(12.5).strong().color(pal().text));
                cell(ui, num(tracker::n(&m["matches_played"])));
                cell(ui, format!("{:.0}%", tracker::share(tracker::n(&m["wins"]), tracker::n(&m["wins"]) + tracker::n(&m["losses"]))));
                cell(ui, format!("{:.0}%", tracker::share(tracker::n(&m["round_wins"]), tracker::n(&m["round_wins"]) + tracker::n(&m["round_losses"]))));
                cell(ui, format!("{:.2}", tracker::ratio(tracker::n(&m["kills"]), tracker::n(&m["deaths"]))));
                cell(ui, format!("{:.0}%", tracker::share(tracker::n(&m["headshots"]), tracker::n(&m["kills"]))));
                ui.end_row();
            }
        });
    });
    note(ui, "Every season and playlist together, most played first.", pal().faint);
}
